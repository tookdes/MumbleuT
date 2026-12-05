//! PulseAudio simple I/O + libopus encode/decode.
//!
//! Capture and playback each run on their own OS thread. Encoded Opus frames
//! are pushed to the protocol thread through an `mpsc` channel; incoming
//! frames are mixed by writing them sequentially to Pulse (good enough for a
//! phone-sized conference).

mod pulse_ctl;

use libc::{c_int, c_void};
use std::collections::{HashMap, VecDeque};
use std::ffi::CString;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

const SAMPLE_RATE: i32 = 48000;
const OPUS_CHANNELS: i32 = 1;
const PULSE_CHANNELS: u8 = 2;
const FRAME_SAMPLES: usize = 960; // 20 ms at 48 kHz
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

#[derive(Debug, Clone)]
pub struct EncodedFrame {
    pub opus: Vec<u8>,
    pub terminator: bool,
}

pub struct AudioEngine {
    capture_tx: Sender<EncodedFrame>,
    capture_rx: Arc<Mutex<Receiver<EncodedFrame>>>,
    play_tx: Mutex<Sender<(u32, Vec<u8>, bool)>>,
    play_rx: Mutex<Option<Receiver<(u32, Vec<u8>, bool)>>>,
    running: Arc<AtomicBool>,
    ptt: Arc<AtomicBool>,
    vad: Arc<AtomicBool>,
    muted: Arc<AtomicBool>,
    deafened: Arc<AtomicBool>,
    capture_ok: Arc<AtomicBool>,
    playback_ok: Arc<AtomicBool>,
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
            vad: Arc::new(AtomicBool::new(false)),
            muted: Arc::new(AtomicBool::new(false)),
            deafened: Arc::new(AtomicBool::new(false)),
            capture_ok: Arc::new(AtomicBool::new(false)),
            playback_ok: Arc::new(AtomicBool::new(false)),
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

    pub fn last_error(&self) -> String {
        self.last_error.lock().unwrap().clone()
    }

    pub fn set_ptt(&self, down: bool) {
        self.ptt.store(down, Ordering::SeqCst);
    }

    pub fn set_vad(&self, on: bool) {
        self.vad.store(on, Ordering::SeqCst);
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

    pub fn push_remote(&self, session: u32, opus: Vec<u8>, terminator: bool) {
        let _ = self.play_tx.lock().unwrap().send((session, opus, terminator));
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
        // Ubuntu Touch stream-restore mutes `multimedia` sink-inputs.
        // Phone/VoIP role stays unmuted (same as cellular calls).
        std::env::set_var("PULSE_PROP_media.role", "phone");
        std::env::set_var("PULSE_PROP_application.name", "MumbleuT");
        std::env::set_var("PULSE_PROP_media.name", "Voice");
        self.capture_ok.store(false, Ordering::SeqCst);
        self.playback_ok.store(false, Ordering::SeqCst);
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
        let vad = Arc::clone(&self.vad);
        let muted = Arc::clone(&self.muted);
        let capture_ok = Arc::clone(&self.capture_ok);
        let last_error = Arc::clone(&self.last_error);
        let tx = self.capture_tx.clone();
        let capture = thread::spawn(move || {
            capture_loop(running, ptt, vad, muted, tx, capture_ok, last_error)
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
    vad: Arc<AtomicBool>,
    muted: Arc<AtomicBool>,
    tx: Sender<EncodedFrame>,
    capture_ok: Arc<AtomicBool>,
    last_error: Arc<Mutex<String>>,
) {
    let spec = playback_spec();
    let name = CString::new("MumbleuT").unwrap();
    let stream = CString::new("capture").unwrap();
    let mut error = 0;
    let pa = unsafe {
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
    if pa.is_null() {
        let msg = format!("capture open failed: {}", pa_error(error));
        eprintln!("[audio] {msg}");
        *last_error.lock().unwrap() = msg;
        return;
    }
    eprintln!("[audio] capture open 48000/2");
    capture_ok.store(true, Ordering::SeqCst);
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
        unsafe { pa_simple_free(pa) };
        capture_ok.store(false, Ordering::SeqCst);
        return;
    }

    let mut stereo = vec![0i16; FRAME_SAMPLES * PULSE_CHANNELS as usize];
    let mut pcm = vec![0i16; FRAME_SAMPLES];
    let mut encoded = vec![0u8; 400];
    let mut was_talking = false;
    while running.load(Ordering::SeqCst) {
        let mut err = 0;
        let rc = unsafe {
            pa_simple_read(
                pa,
                stereo.as_mut_ptr() as *mut c_void,
                stereo.len() * 2,
                &mut err,
            )
        };
        if rc < 0 {
            thread::sleep(Duration::from_millis(20));
            continue;
        }
        if muted.load(Ordering::SeqCst) {
            if was_talking {
                let _ = tx.send(EncodedFrame {
                    opus: Vec::new(),
                    terminator: true,
                });
                was_talking = false;
            }
            continue;
        }
        for i in 0..FRAME_SAMPLES {
            let left = i32::from(stereo[i * 2]);
            let right = i32::from(stereo[i * 2 + 1]);
            pcm[i] = ((left + right) / 2) as i16;
        }
        let energy = pcm_energy(&pcm);
        let talking = ptt.load(Ordering::SeqCst)
            || (vad.load(Ordering::SeqCst) && energy > 800);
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
                });
                if !was_talking {
                    eprintln!("[audio] capture talking energy={energy}");
                }
                was_talking = true;
            }
        } else if was_talking {
            let _ = tx.send(EncodedFrame {
                opus: Vec::new(),
                terminator: true,
            });
            was_talking = false;
        }
    }
    unsafe {
        opus_encoder_destroy(encoder);
        pa_simple_free(pa);
    }
}

fn playback_loop(
    running: Arc<AtomicBool>,
    deafened: Arc<AtomicBool>,
    rx: Receiver<(u32, Vec<u8>, bool)>,
    playback_ok: Arc<AtomicBool>,
    last_error: Arc<Mutex<String>>,
) {
    let spec = playback_spec();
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
            std::ptr::null(),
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

    // Jitter buffer: one queue per speaker. We always emit a 20 ms frame on a
    // fixed clock (silence when idle) so the sink never underruns; bursts are
    // absorbed by the queue instead of being written back-to-back.
    const FRAME_US: u64 = 20_000;
    const MAX_QUEUE: usize = 25; // ~500 ms cap bounds latency
    const PRIME_FRAMES: usize = 6; // ~120 ms prebuffer absorbs jitter
    const PLC_MAX: u32 = 50; // conceal up to ~1 s of loss
    let mut decoders: HashMap<u32, *mut c_void> = HashMap::new();
    let mut queues: HashMap<u32, VecDeque<Vec<u8>>> = HashMap::new();
    let mut primed: HashMap<u32, bool> = HashMap::new();
    let mut active: HashMap<u32, bool> = HashMap::new();
    let mut plc: HashMap<u32, u32> = HashMap::new();
    let mut clock = Instant::now();
    let mut out = vec![0i16; FRAME_SAMPLES * 2];
    let mut pcm = vec![0i16; FRAME_SAMPLES];
    let mut mix = vec![0i32; FRAME_SAMPLES];

    'main: while running.load(Ordering::SeqCst) {
        // Pull everything the network side has queued up for us.
        loop {
            match rx.try_recv() {
                Ok((session, opus, term)) => {
                    if opus.is_empty() {
                        if term {
                            active.insert(session, false);
                        }
                        continue;
                    }
                    let q = queues.entry(session).or_default();
                    q.push_back(opus);
                    while q.len() > MAX_QUEUE {
                        q.pop_front();
                    }
                    plc.insert(session, 0);
                    // A terminator may also carry the last data frame; let it
                    // play, then stop concealing once the queue drains.
                    active.insert(session, !term);
                }
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => break 'main,
            }
        }

        for v in mix.iter_mut() {
            *v = 0;
        }
        if deafened.load(Ordering::SeqCst) {
            queues.clear();
            primed.clear();
            active.clear();
            plc.clear();
        } else {
            let mut sessions: Vec<u32> = queues.keys().copied().collect();
            for k in active.keys() {
                if !sessions.contains(k) {
                    sessions.push(*k);
                }
            }
            for session in sessions {
                let queued = queues.get(&session).map(|q| q.len()).unwrap_or(0);
                if queued == 0 {
                    // Packet lost while the speaker is still active: conceal.
                    if *active.get(&session).unwrap_or(&false) {
                        let c = plc.entry(session).or_insert(0);
                        *c += 1;
                        if *c > PLC_MAX {
                            active.insert(session, false);
                            continue;
                        }
                        let decoder = *decoders.entry(session).or_insert_with(|| {
                            let mut err = 0;
                            unsafe { opus_decoder_create(SAMPLE_RATE, OPUS_CHANNELS, &mut err) }
                        });
                        if decoder.is_null() {
                            continue;
                        }
                        let n = unsafe {
                            opus_decode(
                                decoder,
                                std::ptr::null(),
                                0,
                                pcm.as_mut_ptr(),
                                FRAME_SAMPLES as c_int,
                                0,
                            )
                        };
                        if n > 0 {
                            for i in 0..(n as usize).min(FRAME_SAMPLES) {
                                mix[i] += i32::from(pcm[i]);
                            }
                        }
                    }
                    continue;
                }
                if !*primed.get(&session).unwrap_or(&false) {
                    if queued < PRIME_FRAMES {
                        continue;
                    }
                    primed.insert(session, true);
                }
                let opus = queues.get_mut(&session).unwrap().pop_front().unwrap();
                plc.insert(session, 0);
                let decoder = *decoders.entry(session).or_insert_with(|| {
                    let mut err = 0;
                    unsafe { opus_decoder_create(SAMPLE_RATE, OPUS_CHANNELS, &mut err) }
                });
                if decoder.is_null() {
                    continue;
                }
                let n = unsafe {
                    opus_decode(
                        decoder,
                        opus.as_ptr(),
                        opus.len() as c_int,
                        pcm.as_mut_ptr(),
                        FRAME_SAMPLES as c_int,
                        0,
                    )
                };
                if n > 0 {
                    for i in 0..(n as usize).min(FRAME_SAMPLES) {
                        mix[i] += i32::from(pcm[i]);
                    }
                }
            }
        }

        for i in 0..FRAME_SAMPLES {
            let v = mix[i].clamp(-32768, 32767) as i16;
            out[i * 2] = v;
            out[i * 2 + 1] = v;
        }
        let mut err = 0;
        unsafe {
            pa_simple_write(pa, out.as_ptr() as *const c_void, out.len() * 2, &mut err);
        }

        // Fixed 20 ms cadence keeps the sink fed evenly.
        clock += Duration::from_micros(FRAME_US);
        let now = Instant::now();
        if clock > now {
            thread::sleep(clock - now);
        } else {
            // Fell behind (e.g. resume): resync the clock instead of bursting.
            clock = now;
        }
    }
    for decoder in decoders.values() {
        if !decoder.is_null() {
            unsafe { opus_decoder_destroy(*decoder) };
        }
    }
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

/// Encode one 20 ms mono frame (960 samples @ 48 kHz) to Opus. Each call
/// creates a short-lived encoder; intended for diagnostics/tests, not the
/// capture hot path.
pub fn encode_opus_20ms(pcm: &[i16]) -> Vec<u8> {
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
    fn silence_is_below_vad_threshold() {
        let silence = vec![0i16; 960];
        assert!(pcm_energy(&silence) < 800);
        let loud = vec![3000i16; 960];
        assert!(pcm_energy(&loud) > 800);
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
