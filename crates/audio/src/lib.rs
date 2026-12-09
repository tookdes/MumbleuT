//! PulseAudio simple I/O + libopus encode/decode.
//!
//! Capture and playback each run on their own OS thread. Encoded Opus frames
//! are pushed to the protocol thread through an `mpsc` channel; incoming
//! frames are mixed by writing them sequentially to Pulse (good enough for a
//! phone-sized conference).

mod pulse_ctl;

use libc::{c_int, c_void};
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::ffi::CString;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

const SAMPLE_RATE: i32 = 48000;
const OPUS_CHANNELS: i32 = 1;
const PULSE_CHANNELS: u8 = 2;
const FRAME_SAMPLES: usize = 960; // 20 ms at 48 kHz
const MUMBLE_SEQUENCE_SAMPLES: usize = (SAMPLE_RATE as usize) / 100; // 480 = 10 ms
const MAX_OPUS_PACKET_SAMPLES: usize = (SAMPLE_RATE as usize) * 120 / 1000; // 120 ms
const OPUS_APPLICATION_VOIP: i32 = 2048;
const PA_STREAM_PLAYBACK: i32 = 1;
const PA_STREAM_RECORD: i32 = 2;
const PA_SAMPLE_S16LE: i32 = 3;
const PLAYBACK_STREAM: &str = "MumbleuT voice out";

/// PulseAudio 8.0 `pa_sample_spec`: format, then rate, then channels.
/// (`sizeof == 12`, channels sits at offset 8 — not next to format.)
#[repr(C)]
struct PaSampleSpec {
    format: i32,
    rate: u32,
    channels: u8,
    _pad: [u8; 3],
}

#[repr(C)]
struct PaBufferAttr {
    maxlength: u32,
    tlength: u32,
    prebuf: u32,
    minreq: u32,
    fragsize: u32,
}

const PA_ATTR_UNSET: u32 = u32::MAX;
const FRAME_BYTES_STEREO: u32 = (FRAME_SAMPLES as u32) * (PULSE_CHANNELS as u32) * 2;

fn playback_attr() -> PaBufferAttr {
    PaBufferAttr {
        maxlength: PA_ATTR_UNSET,
        tlength: FRAME_BYTES_STEREO * 4, // ~80 ms
        prebuf: FRAME_BYTES_STEREO,
        minreq: FRAME_BYTES_STEREO,
        fragsize: PA_ATTR_UNSET,
    }
}

fn capture_attr() -> PaBufferAttr {
    PaBufferAttr {
        maxlength: PA_ATTR_UNSET,
        tlength: PA_ATTR_UNSET,
        prebuf: PA_ATTR_UNSET,
        minreq: PA_ATTR_UNSET,
        fragsize: FRAME_BYTES_STEREO, // request one 20 ms capture fragment
    }
}

fn playback_spec() -> PaSampleSpec {
    PaSampleSpec {
        format: PA_SAMPLE_S16LE,
        rate: SAMPLE_RATE as u32,
        channels: PULSE_CHANNELS,
        _pad: [0; 3],
    }
}

extern "C" {
    fn opus_encoder_create(
        fs: c_int,
        channels: c_int,
        application: c_int,
        error: *mut c_int,
    ) -> *mut c_void;
    fn opus_encoder_destroy(st: *mut c_void);
    fn opus_encode(
        st: *mut c_void,
        pcm: *const i16,
        frame_size: c_int,
        data: *mut u8,
        max_data_bytes: c_int,
    ) -> c_int;
    fn opus_decoder_create(fs: c_int, channels: c_int, error: *mut c_int) -> *mut c_void;
    fn opus_decoder_destroy(st: *mut c_void);
    fn opus_decode(
        st: *mut c_void,
        data: *const u8,
        len: c_int,
        pcm: *mut i16,
        frame_size: c_int,
        decode_fec: c_int,
    ) -> c_int;
}

extern "C" {
    fn pa_simple_new(
        server: *const libc::c_char,
        name: *const libc::c_char,
        dir: c_int,
        dev: *const libc::c_char,
        stream_name: *const libc::c_char,
        ss: *const PaSampleSpec,
        map: *const c_void,
        attr: *const c_void,
        error: *mut c_int,
    ) -> *mut c_void;
    fn pa_simple_free(s: *mut c_void);
    fn pa_simple_read(s: *mut c_void, data: *mut c_void, bytes: usize, error: *mut c_int) -> c_int;
    fn pa_simple_write(s: *mut c_void, data: *const c_void, bytes: usize, error: *mut c_int)
        -> c_int;
}

extern "C" {
    fn pa_strerror(error: c_int) -> *const libc::c_char;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum TransmitMode {
    /// Push-to-talk: mic opens and transmits only while the PTT key is held.
    Ptt = 0,
    /// Voice activity: mic stays open to monitor input, transmits only when voice exceeds threshold.
    Vad = 1,
    /// Continuous: mic stays open and transmits continuously whenever not muted.
    Continuous = 2,
}

impl TransmitMode {
    pub fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::Vad,
            2 => Self::Continuous,
            _ => Self::Ptt,
        }
    }

    pub fn from_str(s: &str) -> Self {
        match s {
            "vad" => Self::Vad,
            "continuous" => Self::Continuous,
            _ => Self::Ptt,
        }
    }
}

#[derive(Debug, Clone)]
pub struct EncodedFrame {
    pub opus: Vec<u8>,
    pub terminator: bool,
    /// Mumble frame_number advances in 10 ms units.
    pub sequence_span: u64,
}

#[derive(Debug)]
enum PlayEvent {
    Voice {
        session: u32,
        sequence: u64,
        opus: Vec<u8>,
        terminator: bool,
    },
    Remove(u32),
}

struct SpeakerState {
    decoder: *mut c_void,
    queue: BTreeMap<u64, (Vec<u8>, bool)>,
    expected: Option<u64>,
    first_queued: Option<Instant>,
    primed: bool,
    active: bool,
    plc_10ms: u32,
    last_step: u64,
    pending_pcm: VecDeque<i16>,
    end_after_pcm: bool,
}

impl SpeakerState {
    fn new() -> Self {
        Self {
            decoder: std::ptr::null_mut(),
            queue: BTreeMap::new(),
            expected: None,
            first_queued: None,
            primed: false,
            active: false,
            plc_10ms: 0,
            last_step: 2,
            pending_pcm: VecDeque::new(),
            end_after_pcm: false,
        }
    }

    fn clear_all(&mut self) {
        self.queue.clear();
        self.reset_timeline();
    }

    fn reset_timeline(&mut self) {
        self.expected = None;
        self.first_queued = None;
        self.primed = false;
        self.active = false;
        self.plc_10ms = 0;
        self.last_step = 2;
        self.pending_pcm.clear();
        self.end_after_pcm = false;
    }

    fn finish_spurt_preserving_queue(&mut self) {
        self.expected = None;
        self.primed = false;
        self.plc_10ms = 0;
        self.last_step = 2;
        self.pending_pcm.clear();
        self.end_after_pcm = false;
        self.active = !self.queue.is_empty();
        self.first_queued = self.active.then(Instant::now);
    }
}

impl Drop for SpeakerState {
    fn drop(&mut self) {
        if !self.decoder.is_null() {
            unsafe { opus_decoder_destroy(self.decoder) };
            self.decoder = std::ptr::null_mut();
        }
    }
}

pub struct AudioEngine {
    capture_tx: Sender<EncodedFrame>,
    capture_rx: Arc<Mutex<Receiver<EncodedFrame>>>,
    play_tx: Mutex<Sender<PlayEvent>>,
    play_rx: Mutex<Option<Receiver<PlayEvent>>>,
    running: Arc<AtomicBool>,
    ptt: Arc<AtomicBool>,
    transmit_mode: Arc<AtomicU8>,
    muted: Arc<AtomicBool>,
    deafened: Arc<AtomicBool>,
    capture_ok: Arc<AtomicBool>,
    playback_ok: Arc<AtomicBool>,
    mic_talking: Arc<AtomicBool>,
    last_error: Arc<Mutex<String>>,
    threads: Mutex<Vec<JoinHandle<()>>>,
}

impl AudioEngine {
    pub fn new() -> Self {
        let (capture_tx, capture_rx) = mpsc::channel();
        let (play_tx, play_rx) = mpsc::channel();
        Self {
            capture_tx,
            capture_rx: Arc::new(Mutex::new(capture_rx)),
            play_tx: Mutex::new(play_tx),
            play_rx: Mutex::new(Some(play_rx)),
            running: Arc::new(AtomicBool::new(false)),
            ptt: Arc::new(AtomicBool::new(false)),
            transmit_mode: Arc::new(AtomicU8::new(TransmitMode::Ptt as u8)),
            muted: Arc::new(AtomicBool::new(false)),
            deafened: Arc::new(AtomicBool::new(false)),
            capture_ok: Arc::new(AtomicBool::new(false)),
            playback_ok: Arc::new(AtomicBool::new(false)),
            mic_talking: Arc::new(AtomicBool::new(false)),
            last_error: Arc::new(Mutex::new(String::new())),
            threads: Mutex::new(Vec::new()),
        }
    }

    pub fn capture_ok(&self) -> bool {
        self.capture_ok.load(Ordering::SeqCst)
    }

    pub fn playback_ok(&self) -> bool {
        self.playback_ok.load(Ordering::SeqCst)
    }

    /// True while the microphone stream is open (VAD/Continuous when unmuted, or PTT held).
    pub fn mic_open(&self) -> bool {
        self.capture_ok.load(Ordering::SeqCst)
    }

    /// True while captured audio is actually being encoded/sent.
    pub fn mic_talking(&self) -> bool {
        self.mic_talking.load(Ordering::SeqCst)
    }

    pub fn last_error(&self) -> String {
        self.last_error.lock().unwrap().clone()
    }

    pub fn set_ptt(&self, down: bool) {
        self.ptt.store(down, Ordering::SeqCst);
    }

    pub fn set_transmit_mode(&self, mode: TransmitMode) {
        self.transmit_mode.store(mode as u8, Ordering::SeqCst);
    }

    pub fn set_vad(&self, on: bool) {
        self.set_transmit_mode(if on {
            TransmitMode::Vad
        } else {
            TransmitMode::Ptt
        });
    }

    pub fn set_muted(&self, on: bool) {
        self.muted.store(on, Ordering::SeqCst);
        if on {
            self.ptt.store(false, Ordering::SeqCst);
        }
    }

    pub fn set_deafened(&self, on: bool) {
        self.deafened.store(on, Ordering::SeqCst);
    }

    pub fn push_remote(
        &self,
        session: u32,
        sequence: u64,
        opus: Vec<u8>,
        terminator: bool,
    ) {
        let _ = self.play_tx.lock().unwrap().send(PlayEvent::Voice {
            session,
            sequence,
            opus,
            terminator,
        });
    }

    pub fn remove_remote(&self, session: u32) {
        let _ = self.play_tx.lock().unwrap().send(PlayEvent::Remove(session));
    }

    pub fn take_captured(&self) -> Vec<EncodedFrame> {
        let rx = self.capture_rx.lock().unwrap();
        let mut out = Vec::new();
        while let Ok(frame) = rx.try_recv() {
            out.push(frame);
        }
        out
    }

    pub fn start(&self) {
        if self.running.swap(true, Ordering::SeqCst) {
            return;
        }
        self.capture_ok.store(false, Ordering::SeqCst);
        self.playback_ok.store(false, Ordering::SeqCst);
        self.mic_talking.store(false, Ordering::SeqCst);
        *self.last_error.lock().unwrap() = String::new();
        let play_rx = {
            let mut slot = self.play_rx.lock().unwrap();
            if slot.is_none() {
                let (tx, rx) = mpsc::channel();
                *self.play_tx.lock().unwrap() = tx;
                *slot = Some(rx);
            }
            slot.take().unwrap()
        };
        let running = Arc::clone(&self.running);
        let ptt = Arc::clone(&self.ptt);
        let transmit_mode = Arc::clone(&self.transmit_mode);
        let muted = Arc::clone(&self.muted);
        let capture_ok = Arc::clone(&self.capture_ok);
        let mic_talking = Arc::clone(&self.mic_talking);
        let last_error = Arc::clone(&self.last_error);
        let tx = self.capture_tx.clone();
        let capture = thread::spawn(move || {
            capture_loop(
                running,
                ptt,
                transmit_mode,
                muted,
                tx,
                capture_ok,
                mic_talking,
                last_error,
            )
        });

        let running = Arc::clone(&self.running);
        let deafened = Arc::clone(&self.deafened);
        let playback_ok = Arc::clone(&self.playback_ok);
        let last_error = Arc::clone(&self.last_error);
        let play = thread::spawn(move || {
            playback_loop(running, deafened, play_rx, playback_ok, last_error)
        });

        let mut threads = self.threads.lock().unwrap();
        threads.push(capture);
        threads.push(play);
    }

    pub fn stop(&self) {
        self.running.store(false, Ordering::SeqCst);
        let mut threads = self.threads.lock().unwrap();
        for handle in threads.drain(..) {
            let _ = handle.join();
        }
        // Only drain after joining: the old producer must not race a new session.
        let captured = self.capture_rx.lock().unwrap();
        while captured.try_recv().is_ok() {}
        self.ptt.store(false, Ordering::SeqCst);
        self.capture_ok.store(false, Ordering::SeqCst);
        self.playback_ok.store(false, Ordering::SeqCst);
        self.mic_talking.store(false, Ordering::SeqCst);
        let (tx, rx) = mpsc::channel();
        *self.play_tx.lock().unwrap() = tx;
        *self.play_rx.lock().unwrap() = Some(rx);
    }
}

impl Default for AudioEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for AudioEngine {
    fn drop(&mut self) {
        self.stop();
    }
}

fn capture_loop(
    running: Arc<AtomicBool>,
    ptt: Arc<AtomicBool>,
    transmit_mode: Arc<AtomicU8>,
    muted: Arc<AtomicBool>,
    tx: Sender<EncodedFrame>,
    capture_ok: Arc<AtomicBool>,
    mic_talking: Arc<AtomicBool>,
    last_error: Arc<Mutex<String>>,
) {
    let spec = playback_spec();
    let attr = capture_attr();
    let name = CString::new("MumbleuT").unwrap();
    let stream_name = CString::new("MumbleuT voice in").unwrap();

    let mut enc_error = 0;
    let encoder = unsafe {
        opus_encoder_create(
            SAMPLE_RATE,
            OPUS_CHANNELS,
            OPUS_APPLICATION_VOIP,
            &mut enc_error,
        )
    };
    if encoder.is_null() {
        eprintln!("[audio] opus encoder failed: {enc_error}");
        return;
    }

    let mut stream: *mut c_void = std::ptr::null_mut();
    let mut stereo = vec![0i16; FRAME_SAMPLES * PULSE_CHANNELS as usize];
    let mut pcm = vec![0i16; FRAME_SAMPLES];
    let mut encoded = vec![0u8; 400];
    let mut was_talking = false;
    let mut vad_hangover = 0u8;

    while running.load(Ordering::SeqCst) {
        // Microphone capture is open when unmuted and either:
        //  - voice activity / continuous mode is active, or
        //  - push-to-talk key is currently held.
        let mode = TransmitMode::from_u8(transmit_mode.load(Ordering::SeqCst));
        let want_mic = !muted.load(Ordering::SeqCst)
            && (mode != TransmitMode::Ptt || ptt.load(Ordering::SeqCst));

        if !want_mic {
            if !stream.is_null() {
                if was_talking {
                    let _ = tx.send(EncodedFrame {
                        opus: Vec::new(),
                        terminator: true,
                        sequence_span: 1,
                    });
                    was_talking = false;
                }
                unsafe { pa_simple_free(stream) };
                stream = std::ptr::null_mut();
                capture_ok.store(false, Ordering::SeqCst);
                mic_talking.store(false, Ordering::SeqCst);
                eprintln!("[audio] mic closed");
            }
            thread::sleep(Duration::from_millis(20));
            continue;
        }

        if stream.is_null() {
            let mut error = 0;
            stream = unsafe {
                pa_simple_new(
                    std::ptr::null(),
                    name.as_ptr(),
                    PA_STREAM_RECORD,
                    std::ptr::null(),
                    stream_name.as_ptr(),
                    &spec,
                    std::ptr::null(),
                    &attr as *const PaBufferAttr as *const c_void,
                    &mut error,
                )
            };
            if stream.is_null() {
                let msg = format!("capture open failed: {}", pa_error(error));
                eprintln!("[audio] {msg}");
                *last_error.lock().unwrap() = msg;
                capture_ok.store(false, Ordering::SeqCst);
                thread::sleep(Duration::from_millis(300));
                continue;
            }
            eprintln!("[audio] mic open");
            capture_ok.store(true, Ordering::SeqCst);
            vad_hangover = 0;
        }

        let mut err = 0;
        let rc = unsafe {
            pa_simple_read(
                stream,
                stereo.as_mut_ptr() as *mut c_void,
                stereo.len() * 2,
                &mut err,
            )
        };
        if rc < 0 {
            let msg = format!("capture read failed: {}", pa_error(err));
            eprintln!("[audio] {msg}");
            *last_error.lock().unwrap() = msg;
            unsafe { pa_simple_free(stream) };
            stream = std::ptr::null_mut();
            capture_ok.store(false, Ordering::SeqCst);
            mic_talking.store(false, Ordering::SeqCst);
            thread::sleep(Duration::from_millis(100));
            continue;
        }

        for i in 0..FRAME_SAMPLES {
            let left = i32::from(stereo[i * 2]);
            let right = i32::from(stereo[i * 2 + 1]);
            pcm[i] = ((left + right) / 2) as i16;
        }
        let energy = pcm_energy(&pcm);
        let mode = TransmitMode::from_u8(transmit_mode.load(Ordering::SeqCst));
        let talking = match mode {
            TransmitMode::Ptt => {
                vad_hangover = 0;
                ptt.load(Ordering::SeqCst)
            }
            TransmitMode::Vad => {
                if energy > 800 {
                    vad_hangover = 15; // 300 ms prevents word-internal VAD chopping.
                } else {
                    vad_hangover = vad_hangover.saturating_sub(1);
                }
                vad_hangover > 0
            }
            TransmitMode::Continuous => {
                vad_hangover = 0;
                true
            }
        };
        if talking {
            let n = unsafe {
                opus_encode(
                    encoder,
                    pcm.as_ptr(),
                    FRAME_SAMPLES as c_int,
                    encoded.as_mut_ptr(),
                    encoded.len() as c_int,
                )
            };
            if n > 0 {
                let _ = tx.send(EncodedFrame {
                    opus: encoded[..n as usize].to_vec(),
                    terminator: false,
                    sequence_span: sequence_step_from_samples(FRAME_SAMPLES),
                });
                if !was_talking {
                    eprintln!("[audio] mic talking energy={energy}");
                }
                was_talking = true;
                mic_talking.store(true, Ordering::SeqCst);
            }
        } else if was_talking {
            // Send one final 20 ms Opus frame with the terminator attached,
            // matching Mumble's normal "last audio frame" semantics.
            let n = unsafe {
                opus_encode(
                    encoder,
                    pcm.as_ptr(),
                    FRAME_SAMPLES as c_int,
                    encoded.as_mut_ptr(),
                    encoded.len() as c_int,
                )
            };
            if n > 0 {
                let _ = tx.send(EncodedFrame {
                    opus: encoded[..n as usize].to_vec(),
                    terminator: true,
                    sequence_span: sequence_step_from_samples(FRAME_SAMPLES),
                });
            } else {
                let _ = tx.send(EncodedFrame {
                    opus: Vec::new(),
                    terminator: true,
                    sequence_span: 1,
                });
            }
            was_talking = false;
            mic_talking.store(false, Ordering::SeqCst);
        } else {
            mic_talking.store(false, Ordering::SeqCst);
        }
    }
    if !stream.is_null() {
        unsafe { pa_simple_free(stream) };
    }
    capture_ok.store(false, Ordering::SeqCst);
    mic_talking.store(false, Ordering::SeqCst);
    unsafe { opus_encoder_destroy(encoder) };
}

fn playback_loop(
    running: Arc<AtomicBool>,
    deafened: Arc<AtomicBool>,
    rx: Receiver<PlayEvent>,
    playback_ok: Arc<AtomicBool>,
    last_error: Arc<Mutex<String>>,
) {
    let spec = playback_spec();
    let attr = playback_attr();
    let name = CString::new("MumbleuT").unwrap();
    let stream = CString::new(PLAYBACK_STREAM).unwrap();
    let mut error = 0;
    let pa = unsafe {
        pa_simple_new(
            std::ptr::null(),
            name.as_ptr(),
            PA_STREAM_PLAYBACK,
            std::ptr::null(),
            stream.as_ptr(),
            &spec,
            std::ptr::null(),
            &attr as *const PaBufferAttr as *const c_void,
            &mut error,
        )
    };
    if pa.is_null() {
        let msg = format!("playback open failed: {}", pa_error(error));
        eprintln!("[audio] {msg}");
        *last_error.lock().unwrap() = msg;
        while running.load(Ordering::SeqCst) {
            let _ = rx.recv_timeout(Duration::from_millis(200));
        }
        return;
    }
    eprintln!("[audio] playback open 48000/2");
    playback_ok.store(true, Ordering::SeqCst);
    pulse_ctl::spawn_unmute_watcher(PLAYBACK_STREAM.to_string(), Arc::clone(&running));

    // Sequence-aware jitter buffer. Mumble frame_number is measured in
    // 10 ms units (480 samples at 48 kHz), while one Opus packet may contain
    // 10/20/40/60 ms or even multiple frames up to 120 ms. Decode into a
    // per-speaker PCM queue and feed Pulse in fixed 20 ms chunks.
    const MAX_QUEUE: usize = 25;
    const PRIME_PACKETS: usize = 6;
    const PLC_MAX_10MS: u32 = 10; // conceal at most ~100 ms continuously
    let mut speakers: HashMap<u32, SpeakerState> = HashMap::new();
    let mut out = vec![0i16; FRAME_SAMPLES * 2];
    let mut decode_buf = vec![0i16; MAX_OPUS_PACKET_SAMPLES];
    let mut mix = vec![0i32; FRAME_SAMPLES];

    'main: while running.load(Ordering::SeqCst) {
        loop {
            match rx.try_recv() {
                Ok(PlayEvent::Remove(session)) => {
                    speakers.remove(&session);
                }
                Ok(PlayEvent::Voice {
                    session,
                    sequence,
                    opus,
                    terminator,
                }) => {
                    let state = speakers.entry(session).or_insert_with(SpeakerState::new);

                    // Before priming, accept earlier out-of-order packets and
                    // choose the minimum sequence only when playout starts.
                    if state.primed
                        && state
                            .expected
                            .map(|expected| sequence < expected)
                            .unwrap_or(false)
                    {
                        continue;
                    }

                    state.queue.insert(sequence, (opus, terminator));
                    if !state.end_after_pcm {
                        state.active = true;
                    }
                    if state.first_queued.is_none() {
                        state.first_queued = Some(Instant::now());
                    }

                    while state.queue.len() > MAX_QUEUE {
                        if let Some(oldest) = state.queue.keys().next().copied() {
                            state.queue.remove(&oldest);
                            if state.primed && state.expected == Some(oldest) {
                                state.expected = state.queue.keys().next().copied();
                            }
                        } else {
                            break;
                        }
                    }
                }
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => break 'main,
            }
        }

        for sample in mix.iter_mut() {
            *sample = 0;
        }

        if deafened.load(Ordering::SeqCst) {
            for state in speakers.values_mut() {
                state.clear_all();
            }
        } else {
            for state in speakers.values_mut() {
                if !state.primed && !state.queue.is_empty() {
                    let waited_long_enough = state
                        .first_queued
                        .map(|t| t.elapsed() >= Duration::from_millis(120))
                        .unwrap_or(false);
                    if state.queue.len() >= PRIME_PACKETS || waited_long_enough {
                        state.primed = true;
                        state.expected = state.queue.keys().next().copied();
                    }
                }

                if state.primed {
                    while state.pending_pcm.len() < FRAME_SAMPLES
                        && !state.end_after_pcm
                        && state.active
                    {
                        let Some(expected) = state.expected else {
                            break;
                        };

                        if let Some((opus, terminator)) = state.queue.remove(&expected) {
                            if opus.is_empty() {
                                if terminator {
                                    state.end_after_pcm = true;
                                    state.active = false;
                                } else {
                                    state.expected =
                                        Some(expected.wrapping_add(state.last_step.max(1)));
                                }
                                continue;
                            }

                            if state.decoder.is_null() {
                                let mut err = 0;
                                state.decoder = unsafe {
                                    opus_decoder_create(SAMPLE_RATE, OPUS_CHANNELS, &mut err)
                                };
                            }
                            if state.decoder.is_null() {
                                state.finish_spurt_preserving_queue();
                                break;
                            }

                            let n = unsafe {
                                opus_decode(
                                    state.decoder,
                                    opus.as_ptr(),
                                    opus.len() as c_int,
                                    decode_buf.as_mut_ptr(),
                                    MAX_OPUS_PACKET_SAMPLES as c_int,
                                    0,
                                )
                            };
                            if n > 0 {
                                let samples = n as usize;
                                let step = sequence_step_from_samples(samples);
                                state.last_step = step;
                                state.expected = Some(expected.wrapping_add(step));
                                state.plc_10ms = 0;
                                state
                                    .pending_pcm
                                    .extend(decode_buf[..samples].iter().copied());
                            } else {
                                // The packet occupied one normal packet slot
                                // even if Opus rejected its payload.
                                state.expected =
                                    Some(expected.wrapping_add(state.last_step.max(1)));
                            }

                            if terminator {
                                state.end_after_pcm = true;
                                state.active = false;
                            }
                        } else {
                            let later_frame_exists = state
                                .queue
                                .keys()
                                .next()
                                .copied()
                                .map(|seq| seq > expected)
                                .unwrap_or(false);

                            if !later_frame_exists && !state.queue.is_empty() {
                                break;
                            }

                            let missing_step = state.last_step.max(1);
                            let remaining_plc =
                                PLC_MAX_10MS.saturating_sub(state.plc_10ms) as u64;
                            if remaining_plc == 0 {
                                state.finish_spurt_preserving_queue();
                                break;
                            }

                            let desired_step = missing_step.min(remaining_plc);
                            let concealed_step = legal_plc_step(desired_step);
                            state.expected = Some(expected.wrapping_add(missing_step));
                            state.plc_10ms =
                                state.plc_10ms.saturating_add(concealed_step as u32);

                            if state.decoder.is_null() {
                                let mut err = 0;
                                state.decoder = unsafe {
                                    opus_decoder_create(SAMPLE_RATE, OPUS_CHANNELS, &mut err)
                                };
                            }
                            if state.decoder.is_null() {
                                state.finish_spurt_preserving_queue();
                                break;
                            }

                            let plc_samples =
                                concealed_step as usize * MUMBLE_SEQUENCE_SAMPLES;
                            let n = unsafe {
                                opus_decode(
                                    state.decoder,
                                    std::ptr::null(),
                                    0,
                                    decode_buf.as_mut_ptr(),
                                    plc_samples as c_int,
                                    0,
                                )
                            };
                            if n > 0 {
                                state
                                    .pending_pcm
                                    .extend(decode_buf[..n as usize].iter().copied());
                            }

                            if concealed_step < missing_step {
                                state.end_after_pcm = true;
                                state.active = false;
                            }
                        }
                    }
                }

                let samples_to_mix = FRAME_SAMPLES.min(state.pending_pcm.len());
                for i in 0..samples_to_mix {
                    if let Some(sample) = state.pending_pcm.pop_front() {
                        mix[i] += i32::from(sample);
                    }
                }

                if state.end_after_pcm && state.pending_pcm.is_empty() {
                    state.finish_spurt_preserving_queue();
                }
            }
        }

        for i in 0..FRAME_SAMPLES {
            let v = mix[i].clamp(-32768, 32767) as i16;
            out[i * 2] = v;
            out[i * 2 + 1] = v;
        }
        let mut err = 0;
        let rc = unsafe {
            pa_simple_write(
                pa,
                out.as_ptr() as *const c_void,
                out.len() * 2,
                &mut err,
            )
        };
        if rc < 0 {
            let msg = format!("playback write failed: {}", pa_error(err));
            eprintln!("[audio] {msg}");
            *last_error.lock().unwrap() = msg;
            playback_ok.store(false, Ordering::SeqCst);
            break;
        }
        // pa_simple_write blocks against the configured PulseAudio buffer.
        // Do not add a second software clock; the sink/hardware clock is the
        // sole playout clock.
    }
    playback_ok.store(false, Ordering::SeqCst);
    unsafe { pa_simple_free(pa) };
}

fn pa_error(code: i32) -> String {
    unsafe {
        let ptr = pa_strerror(code);
        if ptr.is_null() {
            format!("pulse error {code}")
        } else {
            std::ffi::CStr::from_ptr(ptr).to_string_lossy().into_owned()
        }
    }
}

fn sequence_step_from_samples(samples: usize) -> u64 {
    ((samples / MUMBLE_SEQUENCE_SAMPLES).max(1)) as u64
}

fn legal_plc_step(desired_10ms: u64) -> u64 {
    match desired_10ms {
        0 => 1,
        1 => 1,       // 10 ms
        2 | 3 => 2,   // 20 ms
        4 | 5 => 4,   // 40 ms
        _ => 6,       // 60 ms, Opus's largest single PLC frame
    }
}

/// Encode one 20 ms mono frame (960 samples @ 48 kHz) to Opus. Each call
/// creates a short-lived encoder; intended for diagnostics/tests, not the
/// capture hot path.
pub fn encode_opus_20ms(pcm: &[i16]) -> Vec<u8> {
    if pcm.len() < FRAME_SAMPLES {
        return Vec::new();
    }
    let mut err = 0;
    let enc = unsafe { opus_encoder_create(SAMPLE_RATE, OPUS_CHANNELS, OPUS_APPLICATION_VOIP, &mut err) };
    if enc.is_null() {
        return Vec::new();
    }
    let mut out = vec![0u8; 400];
    let n = unsafe { opus_encode(enc, pcm.as_ptr(), FRAME_SAMPLES as c_int, out.as_mut_ptr(), 400) };
    unsafe { opus_encoder_destroy(enc) };
    if n > 0 {
        out.truncate(n as usize);
        out
    } else {
        Vec::new()
    }
}

/// Energy of a PCM buffer, used by unit tests for the VAD threshold.
pub fn pcm_energy(samples: &[i16]) -> i32 {
    if samples.is_empty() {
        0
    } else {
        samples.iter().map(|s| i32::from(*s).abs()).sum::<i32>() / samples.len() as i32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stop_clears_pending_capture_and_pressed_ptt() {
        let audio = AudioEngine::new();
        audio.set_ptt(true);
        audio.capture_tx.send(EncodedFrame {
            opus: vec![1], terminator: false, sequence_span: 2,
        }).unwrap();
        audio.stop();
        assert!(audio.take_captured().is_empty());
        assert!(!audio.ptt.load(Ordering::SeqCst));
    }

    #[test]
    fn plc_requests_only_standard_opus_frame_lengths() {
        assert_eq!(legal_plc_step(1), 1);
        assert_eq!(legal_plc_step(2), 2);
        assert_eq!(legal_plc_step(3), 2);
        assert_eq!(legal_plc_step(4), 4);
        assert_eq!(legal_plc_step(5), 4);
        assert_eq!(legal_plc_step(6), 6);
        assert_eq!(legal_plc_step(10), 6);
        assert_eq!(legal_plc_step(12), 6);
    }

    #[test]
    fn mumble_sequence_uses_10ms_units() {
        assert_eq!(sequence_step_from_samples(480), 1);
        assert_eq!(sequence_step_from_samples(960), 2);
        assert_eq!(sequence_step_from_samples(1920), 4);
        assert_eq!(sequence_step_from_samples(2880), 6);
        assert_eq!(sequence_step_from_samples(5760), 12);
    }

    #[test]
    fn transmit_mode_parses_all_variants() {
        assert_eq!(TransmitMode::from_str("ptt"), TransmitMode::Ptt);
        assert_eq!(TransmitMode::from_str("vad"), TransmitMode::Vad);
        assert_eq!(TransmitMode::from_str("continuous"), TransmitMode::Continuous);
        assert_eq!(TransmitMode::from_str("unknown"), TransmitMode::Ptt);
        assert_eq!(TransmitMode::from_u8(TransmitMode::Continuous as u8), TransmitMode::Continuous);
    }

    #[test]
    fn silence_is_below_vad_threshold() {
        let silence = vec![0i16; 960];
        assert!(pcm_energy(&silence) < 800);
        let loud = vec![3000i16; 960];
        assert!(pcm_energy(&loud) > 800);
    }

    #[test]
    fn pulse_buffer_attr_matches_libpulse() {
        assert_eq!(std::mem::size_of::<PaBufferAttr>(), 20);
        assert_eq!(std::mem::offset_of!(PaBufferAttr, maxlength), 0);
        assert_eq!(std::mem::offset_of!(PaBufferAttr, tlength), 4);
        assert_eq!(std::mem::offset_of!(PaBufferAttr, prebuf), 8);
        assert_eq!(std::mem::offset_of!(PaBufferAttr, minreq), 12);
        assert_eq!(std::mem::offset_of!(PaBufferAttr, fragsize), 16);
    }

    #[test]
    fn diagnostic_encoder_rejects_short_pcm() {
        assert!(encode_opus_20ms(&[0i16; 10]).is_empty());
    }

    #[test]
    fn pulse_sample_spec_matches_libpulse() {
        assert_eq!(std::mem::size_of::<PaSampleSpec>(), 12);
        assert_eq!(std::mem::offset_of!(PaSampleSpec, format), 0);
        assert_eq!(std::mem::offset_of!(PaSampleSpec, rate), 4);
        assert_eq!(std::mem::offset_of!(PaSampleSpec, channels), 8);
    }

    #[test]
    fn pulse_unmute_scan_absent_stream_is_safe() {
        // Exercises the libpulse control path with no matching stream; must
        // not crash and must return.
        pulse_ctl::unmute_once("mumbleut-no-such-stream");
    }

    #[test]
    #[ignore = "requires a live PulseAudio server and device"]
    fn pulse_simple_opens_stereo_48k() {
        let spec = playback_spec();
        let name = CString::new("MumbleuT-test").unwrap();
        let stream = CString::new("probe").unwrap();
        let mut error = 0;
        let play = unsafe {
            pa_simple_new(
                std::ptr::null(),
                name.as_ptr(),
                PA_STREAM_PLAYBACK,
                std::ptr::null(),
                stream.as_ptr(),
                &spec,
                std::ptr::null(),
                std::ptr::null(),
                &mut error,
            )
        };
        assert!(
            !play.is_null(),
            "playback open failed: {}",
            pa_error(error)
        );
        unsafe { pa_simple_free(play) };
        error = 0;
        let rec = unsafe {
            pa_simple_new(
                std::ptr::null(),
                name.as_ptr(),
                PA_STREAM_RECORD,
                std::ptr::null(),
                stream.as_ptr(),
                &spec,
                std::ptr::null(),
                std::ptr::null(),
                &mut error,
            )
        };
        assert!(!rec.is_null(), "capture open failed: {}", pa_error(error));
        unsafe { pa_simple_free(rec) };
    }
}
