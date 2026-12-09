//! Session, bookmarks, settings and mock-server facade for MumbleuT.

use mumbleut_audio::{AudioEngine, TransmitMode};
use mumbleut_proto::{ChannelState, UserState};
use mumbleut_protocol::{Command, ConnectOptions, Event};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Sender};
use std::sync::Mutex;
use std::thread::JoinHandle;
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ServerBookmark {
    pub id: String,
    pub name: String,
    pub host: String,
    pub port: u16,
    pub username: String,
    #[serde(default)]
    pub password: String,
    #[serde(default)]
    pub tokens: String,
    #[serde(default)]
    pub fingerprint: String,
}

impl ServerBookmark {
    pub fn new() -> Self {
        Self {
            id: uuid::Uuid::new_v4().to_string(),
            name: "Murmur".into(),
            host: String::new(),
            port: 64738,
            username: "phablet".into(),
            password: String::new(),
            tokens: String::new(),
            fingerprint: String::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Settings {
    pub language: String,
    pub ptt_mode: String,
    pub input_volume: u8,
    pub output_volume: u8,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            language: "zh".into(),
            ptt_mode: "ptt".into(),
            input_volume: 100,
            output_volume: 100,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct ChannelNode {
    pub id: u32,
    pub parent: u32,
    pub name: String,
    pub description: String,
    pub users: Vec<UserNode>,
}

#[derive(Debug, Clone, Serialize)]
pub struct UserNode {
    pub session: u32,
    pub name: String,
    pub channel_id: u32,
    pub self_mute: bool,
    pub self_deaf: bool,
    pub mute: bool,
    pub deaf: bool,
    pub talking: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct ChatLine {
    pub actor: String,
    pub message: String,
    pub ts: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct PendingCert {
    pub sha256: String,
    pub sha1: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ConnStatus {
    Disconnected,
    Connecting,
    Untrusted,
    Connected,
}

struct LiveConn {
    commands: Sender<Command>,
    protocol_thread: JoinHandle<()>,
    forward_thread: JoinHandle<()>,
}

struct Inner {
    data_dir: PathBuf,
    bookmarks: Vec<ServerBookmark>,
    settings: Settings,
    status: ConnStatus,
    error: String,
    welcome: String,
    session: u32,
    current_channel: u32,
    self_mute: bool,
    self_deaf: bool,
    ptt: bool,
    udp_ok: Option<bool>,
    channels: BTreeMap<u32, ChannelState>,
    users: HashMap<u32, UserState>,
    talking: HashMap<u32, u64>,
    chat: Vec<ChatLine>,
    pending_cert: Option<PendingCert>,
    connecting_id: Option<String>,
    mock: bool,
    client_cert_pem: String,
    client_key_pem: String,
    live: Option<LiveConn>,
    generation: u64,
}

impl Inner {
    fn persist(&self) {
        let _ = std::fs::create_dir_all(&self.data_dir);
        if let Ok(body) = serde_json::to_string_pretty(&self.bookmarks) {
            let _ = atomic_write_private(&self.data_dir.join("bookmarks.json"), body.as_bytes());
        }
        if let Ok(body) = serde_json::to_string_pretty(&self.settings) {
            let _ = atomic_write_private(&self.data_dir.join("settings.json"), body.as_bytes());
        }
    }
}

pub struct App {
    inner: Mutex<Inner>,
    audio: AudioEngine,
    events_tx: Sender<(u64, Event)>,
    events_rx: Mutex<mpsc::Receiver<(u64, Event)>>,
}

impl App {
    pub fn open(data_dir: PathBuf, mock: bool) -> Self {
        std::fs::create_dir_all(&data_dir).ok();
        let bookmarks = load_bookmarks(&data_dir);
        let settings = load_settings(&data_dir);
        let (cert_pem, key_pem) = load_or_create_client_cert(&data_dir);
        let (events_tx, events_rx) = mpsc::channel();
        let mut inner = Inner {
            data_dir,
            bookmarks,
            settings,
            status: ConnStatus::Disconnected,
            error: String::new(),
            welcome: String::new(),
            session: 0,
            current_channel: 0,
            self_mute: false,
            self_deaf: false,
            ptt: false,
            udp_ok: None,
            channels: BTreeMap::new(),
            users: HashMap::new(),
            talking: HashMap::new(),
            chat: Vec::new(),
            pending_cert: None,
            connecting_id: None,
            mock,
            client_cert_pem: cert_pem,
            client_key_pem: key_pem,
            live: None,
            generation: 0,
        };
        if mock {
            seed_mock(&mut inner);
        }
        inner.persist();
        let audio = AudioEngine::new();
        audio.set_transmit_mode(TransmitMode::from_str(&inner.settings.ptt_mode));
        Self {
            inner: Mutex::new(inner),
            audio,
            events_tx,
            events_rx: Mutex::new(events_rx),
        }
    }

    pub fn pump(&self) {
        loop {
            let event = {
                let rx = self.events_rx.lock().unwrap();
                rx.try_recv().ok()
            };
            match event {
                Some((generation, event)) => self.handle_event_generation(generation, event),
                None => break,
            }
        }
        for frame in self.audio.take_captured() {
            self.send_voice(frame.opus, frame.terminator, frame.sequence_span);
        }
        self.expire_talking();
    }

    pub(crate) fn handle_event(&self, event: Event) {
        let generation = self.inner.lock().unwrap().generation;
        self.handle_event_generation(generation, event);
    }

    fn handle_event_generation(&self, generation: u64, event: Event) {
        let mut start_audio = false;
        let mut stop_audio = false;
        let mut mute_audio: Option<bool> = None;
        let mut deaf_audio: Option<bool> = None;
        let mut remote: Option<(u32, u64, Vec<u8>, bool)> = None;
        {
            let mut inner = self.inner.lock().unwrap();
            if generation != inner.generation {
                return;
            }
            match event {
                Event::UntrustedCertificate {
                    fingerprint_sha256,
                    fingerprint_sha1,
                } => {
                    inner.status = ConnStatus::Untrusted;
                    inner.pending_cert = Some(PendingCert {
                        sha256: fingerprint_sha256,
                        sha1: fingerprint_sha1,
                    });
                    inner.live = None;
                }
                Event::Connected {
                    session,
                    welcome,
                    max_bandwidth: _,
                } => {
                    inner.status = ConnStatus::Connected;
                    inner.session = session;
                    inner.welcome = welcome;
                    inner.error.clear();
                    // Mumble sends the initial user list before ServerSync identifies us.
                    let own = inner.users.get(&session);
                    let channel = own.and_then(|u| u.channel_id).unwrap_or(0);
                    mute_audio = own.and_then(|u| u.self_mute);
                    deaf_audio = own.and_then(|u| u.self_deaf);
                    inner.current_channel = channel;
                    if let Some(v) = mute_audio {
                        inner.self_mute = v;
                    }
                    if let Some(v) = deaf_audio {
                        inner.self_deaf = v;
                    }
                    start_audio = !inner.mock;
                }
                Event::Rejected { reason } | Event::Disconnected { reason } => {
                    if inner.status == ConnStatus::Untrusted
                        && reason.to_ascii_lowercase().contains("untrusted")
                    {
                        // The protocol thread also returns after emitting the
                        // certificate prompt; keep Untrusted so the UI can
                        // show the fingerprint instead of a blank disconnect.
                    } else {
                        inner.status = ConnStatus::Disconnected;
                        inner.error = reason;
                        inner.live = None;
                        inner.talking.clear();
                        inner.ptt = false;
                        stop_audio = true;
                    }
                }
                Event::ChannelState(ch) => {
                    let entry = inner.channels.entry(ch.channel_id).or_default();
                    entry.channel_id = ch.channel_id;
                    if ch.parent.is_some() { entry.parent = ch.parent; }
                    if ch.name.is_some() { entry.name = ch.name; }
                    if ch.description.is_some() { entry.description = ch.description; }
                    if ch.temporary.is_some() { entry.temporary = ch.temporary; }
                    if ch.position.is_some() { entry.position = ch.position; }
                }
                Event::ChannelRemove { channel_id } => {
                    inner.channels.remove(&channel_id);
                }
                Event::UserState(user) => {
                    if let Some(session) = user.session {
                        let entry = inner.users.entry(session).or_insert_with(|| UserState {
                            session: Some(session),
                            ..UserState::default()
                        });
                        merge_user(entry, &user);
                        if inner.status == ConnStatus::Connected && session == inner.session {
                            if let Some(channel) = user.channel_id {
                                inner.current_channel = channel;
                            }
                            if let Some(v) = user.self_mute {
                                inner.self_mute = v;
                                mute_audio = Some(v);
                            }
                            if let Some(v) = user.self_deaf {
                                inner.self_deaf = v;
                                deaf_audio = Some(v);
                            }
                        }
                    }
                }
                Event::UserRemove { session } => {
                    inner.users.remove(&session);
                    inner.talking.remove(&session);
                    self.audio.remove_remote(session);
                }
                Event::Text(text) => {
                    let actor = text
                        .actor
                        .and_then(|id| inner.users.get(&id))
                        .and_then(|u| u.name.clone())
                        .unwrap_or_else(|| "server".into());
                    inner.chat.push(ChatLine {
                        actor,
                        message: strip_html(&text.message),
                        ts: now_secs(),
                    });
                    if inner.chat.len() > 200 {
                        inner.chat.remove(0);
                    }
                }
                Event::Talking {
                    session,
                    sequence,
                    opus,
                    terminator,
                } => {
                    inner.talking.insert(session, now_secs());
                    remote = Some((session, sequence, opus, terminator));
                }
                Event::UdpReady(ok) => inner.udp_ok = Some(ok),
                Event::PermissionDenied { reason } => inner.error = reason,
                Event::Error { message } => inner.error = message,
            }
        }
        if stop_audio {
            self.audio.stop();
        }
        if let Some(v) = mute_audio {
            self.audio.set_muted(v);
        }
        if let Some(v) = deaf_audio {
            self.audio.set_deafened(v);
        }
        if start_audio {
            self.audio.start();
        }
        if let Some((session, sequence, opus, terminator)) = remote {
            self.audio.push_remote(session, sequence, opus, terminator);
        }
    }

    fn expire_talking(&self) {
        let now = now_secs();
        let mut inner = self.inner.lock().unwrap();
        inner.talking.retain(|_, ts| now.saturating_sub(*ts) < 2);
    }

    fn send_voice(&self, opus: Vec<u8>, terminator: bool, sequence_span: u64) {
        let inner = self.inner.lock().unwrap();
        if let Some(live) = &inner.live {
            let _ = live.commands.send(Command::Voice {
                opus,
                terminator,
                sequence_span,
            });
        }
    }

    pub fn bookmarks(&self) -> Vec<ServerBookmark> {
        self.inner.lock().unwrap().bookmarks.clone()
    }

    pub fn upsert_bookmark(&self, mut bookmark: ServerBookmark) -> ServerBookmark {
        let mut inner = self.inner.lock().unwrap();
        if bookmark.id.is_empty() {
            bookmark.id = uuid::Uuid::new_v4().to_string();
        }
        if let Some(existing) = inner
            .bookmarks
            .iter_mut()
            .find(|item| item.id == bookmark.id)
        {
            if bookmark.fingerprint.is_empty() {
                bookmark.fingerprint = existing.fingerprint.clone();
            }
            *existing = bookmark.clone();
        } else {
            inner.bookmarks.push(bookmark.clone());
        }
        inner.persist();
        bookmark
    }

    pub fn delete_bookmark(&self, id: &str) {
        let mut inner = self.inner.lock().unwrap();
        inner.bookmarks.retain(|item| item.id != id);
        inner.persist();
    }

    pub fn settings(&self) -> Settings {
        self.inner.lock().unwrap().settings.clone()
    }

    pub fn patch_settings(&self, patch: &serde_json::Value) {
        let mut transmit_mode = None;
        {
            let mut inner = self.inner.lock().unwrap();
            if let Some(language) = patch.get("language").and_then(|v| v.as_str()) {
                inner.settings.language = language.to_string();
            }
            if let Some(mode) = patch.get("pttMode").and_then(|v| v.as_str()) {
                let normalized = normalize_ptt_mode(mode);
                inner.settings.ptt_mode = normalized.to_string();
                transmit_mode = Some(TransmitMode::from_str(normalized));
            }
            if let Some(vol) = patch.get("inputVolume").and_then(|v| v.as_u64()) {
                inner.settings.input_volume = vol.min(100) as u8;
            }
            if let Some(vol) = patch.get("outputVolume").and_then(|v| v.as_u64()) {
                inner.settings.output_volume = vol.min(100) as u8;
            }
            inner.persist();
        }
        if let Some(mode) = transmit_mode {
            self.audio.set_transmit_mode(mode);
        }
    }

    pub fn connect(&self, id: &str) -> Result<(), String> {
        self.disconnect();
        let transmit_mode;
        {
            let mut inner = self.inner.lock().unwrap();
            let bookmark = inner
                .bookmarks
                .iter()
                .find(|item| item.id == id)
                .cloned()
                .ok_or_else(|| "server not found".to_string())?;
            inner.generation = inner.generation.wrapping_add(1);
            let generation = inner.generation;
            inner.connecting_id = Some(id.to_string());
            inner.status = ConnStatus::Connecting;
            inner.error.clear();
            inner.channels.clear();
            inner.users.clear();
            inner.chat.clear();
            inner.talking.clear();
            inner.pending_cert = None;
            inner.udp_ok = None;
            transmit_mode = TransmitMode::from_str(&inner.settings.ptt_mode);

            if inner.mock {
                seed_mock(&mut inner);
                inner.status = ConnStatus::Connected;
                inner.session = 1;
                inner.current_channel = 0;
                inner.welcome = "Mock Murmur — 本地演示".into();
                // Mock sessions stay visual-only so cargo tests and offscreen
                // smoke runs do not open PulseAudio.
            } else {
                let tokens = bookmark
                    .tokens
                    .split(',')
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty())
                    .collect();
                let mut trusted = Vec::new();
                if !bookmark.fingerprint.is_empty() {
                    trusted.push(bookmark.fingerprint.clone());
                }
                let opts = ConnectOptions {
                    host: bookmark.host,
                    port: bookmark.port,
                    username: bookmark.username,
                    password: bookmark.password,
                    tokens,
                    trusted_fingerprints: trusted,
                    client_cert_pem: Some(inner.client_cert_pem.clone()),
                    client_key_pem: Some(inner.client_key_pem.clone()),
                };
                let (cmd_tx, cmd_rx) = mpsc::channel();
                let (proto_events_tx, proto_events_rx) = mpsc::channel();
                let protocol_thread = std::thread::spawn(move || {
                    mumbleut_protocol::run(opts, cmd_rx, proto_events_tx)
                });
                let events_tx = self.events_tx.clone();
                let forward_thread = std::thread::spawn(move || {
                    while let Ok(event) = proto_events_rx.recv() {
                        if events_tx.send((generation, event)).is_err() {
                            break;
                        }
                    }
                });
                inner.live = Some(LiveConn {
                    commands: cmd_tx,
                    protocol_thread,
                    forward_thread,
                });
            }
        }
        self.audio.set_transmit_mode(transmit_mode);
        Ok(())
    }

    pub fn disconnect(&self) {
        let live = {
            let mut inner = self.inner.lock().unwrap();
            inner.generation = inner.generation.wrapping_add(1);
            inner.status = ConnStatus::Disconnected;
            inner.ptt = false;
            inner.talking.clear();
            inner.live.take()
        };
        if let Some(live) = live {
            let _ = live.commands.send(Command::Shutdown);
            let _ = live.protocol_thread.join();
            let _ = live.forward_thread.join();
        }
        self.audio.stop();
    }

    pub fn trust_pending(&self) -> Result<(), String> {
        let fingerprint;
        let server_id;
        {
            let inner = self.inner.lock().unwrap();
            let cert = inner
                .pending_cert
                .as_ref()
                .ok_or_else(|| "no pending certificate".to_string())?;
            fingerprint = cert.sha256.clone();
            server_id = inner
                .connecting_id
                .clone()
                .ok_or_else(|| "no connecting server".to_string())?;
        }
        {
            let mut inner = self.inner.lock().unwrap();
            if let Some(bookmark) = inner
                .bookmarks
                .iter_mut()
                .find(|item| item.id == server_id)
            {
                bookmark.fingerprint = fingerprint;
            }
            inner.pending_cert = None;
            inner.persist();
        }
        self.connect(&server_id)
    }

    pub fn join(&self, channel_id: u32) {
        let mut inner = self.inner.lock().unwrap();
        inner.current_channel = channel_id;
        if inner.mock {
            let session = inner.session;
            if let Some(user) = inner.users.get_mut(&session) {
                user.channel_id = Some(channel_id);
            }
            return;
        }
        if let Some(live) = &inner.live {
            let _ = live.commands.send(Command::Join(channel_id));
        }
    }

    pub fn set_self_mute(&self, value: bool) {
        {
            let mut inner = self.inner.lock().unwrap();
            inner.self_mute = value;
            if inner.mock {
                let session = inner.session;
                if let Some(user) = inner.users.get_mut(&session) {
                    user.self_mute = Some(value);
                }
            } else if let Some(live) = &inner.live {
                let _ = live.commands.send(Command::SelfMute(value));
            }
        }
        self.audio.set_muted(value);
    }

    pub fn set_self_deaf(&self, value: bool) {
        {
            let mut inner = self.inner.lock().unwrap();
            inner.self_deaf = value;
            if value {
                inner.self_mute = true;
            }
            if inner.mock {
                let session = inner.session;
                if let Some(user) = inner.users.get_mut(&session) {
                    user.self_deaf = Some(value);
                    if value {
                        user.self_mute = Some(true);
                    }
                }
            } else if let Some(live) = &inner.live {
                let _ = live.commands.send(Command::SelfDeaf(value));
            }
        }
        if value {
            self.audio.set_muted(true);
        }
        self.audio.set_deafened(value);
    }

    pub fn set_ptt(&self, down: bool) {
        {
            let mut inner = self.inner.lock().unwrap();
            inner.ptt = down;
            if inner.mock && down {
                let session = inner.session;
                inner.talking.insert(session, now_secs());
            }
        }
        self.audio.set_ptt(down);
    }

    pub fn send_chat(&self, message: String) {
        let mut inner = self.inner.lock().unwrap();
        let channel = inner.current_channel;
        let name = inner
            .users
            .get(&inner.session)
            .and_then(|u| u.name.clone())
            .unwrap_or_else(|| "me".into());
        inner.chat.push(ChatLine {
            actor: name,
            message: message.clone(),
            ts: now_secs(),
        });
        if inner.mock {
            return;
        }
        if let Some(live) = &inner.live {
            let _ = live.commands.send(Command::Text {
                channel_id: channel,
                message,
            });
        }
    }

    pub fn snapshot(&self) -> serde_json::Value {
        self.pump();
        let inner = self.inner.lock().unwrap();
        let channels = flatten_channels(&inner);
        let server_name = inner
            .connecting_id
            .as_deref()
            .and_then(|id| inner.bookmarks.iter().find(|b| b.id == id))
            .map(|b| {
                if b.name.trim().is_empty() {
                    b.host.clone()
                } else {
                    b.name.clone()
                }
            })
            .unwrap_or_default();
        serde_json::json!({
            "status": inner.status,
            "error": inner.error,
            "welcome": inner.welcome,
            "serverName": server_name,
            "session": inner.session,
            "currentChannel": inner.current_channel,
            "selfMute": inner.self_mute,
            "selfDeaf": inner.self_deaf,
            "audioCapture": self.audio.capture_ok(),
            "audioPlayback": self.audio.playback_ok(),
            "audioError": self.audio.last_error(),
            "micOpen": self.audio.mic_open(),
            "selfTalking": self.audio.mic_talking(),
            "pttMode": inner.settings.ptt_mode,
            "ptt": inner.ptt,
            "udpOk": inner.udp_ok,
            "mock": inner.mock,
            "pendingCert": inner.pending_cert,
            "settings": {
                "language": inner.settings.language,
                "pttMode": inner.settings.ptt_mode,
                "inputVolume": inner.settings.input_volume,
                "outputVolume": inner.settings.output_volume,
            },
            "channels": channels,
            "chat": inner.chat,
        })
    }
}

fn flatten_channels(inner: &Inner) -> Vec<ChannelNode> {
    let mut nodes: Vec<ChannelNode> = inner
        .channels
        .values()
        .map(|ch| ChannelNode {
            id: ch.channel_id,
            parent: ch.parent.unwrap_or(0),
            name: ch.name.clone().unwrap_or_else(|| format!("#{}", ch.channel_id)),
            description: ch.description.clone().unwrap_or_default(),
            users: Vec::new(),
        })
        .collect();
    if nodes.is_empty() {
        nodes.push(ChannelNode {
            id: 0,
            parent: 0,
            name: "Root".into(),
            description: String::new(),
            users: Vec::new(),
        });
    }
    for user in inner.users.values() {
        let Some(session) = user.session else { continue };
        let channel_id = user.channel_id.unwrap_or(0);
        let node = UserNode {
            session,
            name: user.name.clone().unwrap_or_else(|| format!("user-{session}")),
            channel_id,
            self_mute: user.self_mute.unwrap_or(false),
            self_deaf: user.self_deaf.unwrap_or(false),
            mute: user.mute.unwrap_or(false),
            deaf: user.deaf.unwrap_or(false),
            talking: inner.talking.contains_key(&session),
        };
        if let Some(channel) = nodes.iter_mut().find(|ch| ch.id == channel_id) {
            channel.users.push(node);
        } else if let Some(root) = nodes.first_mut() {
            root.users.push(node);
        }
    }
    nodes.sort_by_key(|ch| (ch.parent, ch.id));
    nodes
}

fn merge_user(dst: &mut UserState, src: &UserState) {
    if src.session.is_some() {
        dst.session = src.session;
    }
    if src.name.is_some() {
        dst.name = src.name.clone();
    }
    if src.channel_id.is_some() {
        dst.channel_id = src.channel_id;
    }
    if src.self_mute.is_some() {
        dst.self_mute = src.self_mute;
    }
    if src.self_deaf.is_some() {
        dst.self_deaf = src.self_deaf;
    }
    if src.mute.is_some() {
        dst.mute = src.mute;
    }
    if src.deaf.is_some() {
        dst.deaf = src.deaf;
    }
    if src.comment.is_some() {
        dst.comment = src.comment.clone();
    }
}

fn load_bookmarks(dir: &Path) -> Vec<ServerBookmark> {
    load_json_or_backup(&dir.join("bookmarks.json")).unwrap_or_default()
}

fn normalize_ptt_mode(mode: &str) -> &'static str {
    match mode {
        "vad" => "vad",
        "continuous" => "continuous",
        _ => "ptt",
    }
}

fn load_settings(dir: &Path) -> Settings {
    let mut settings: Settings =
        load_json_or_backup(&dir.join("settings.json")).unwrap_or_default();
    settings.ptt_mode = normalize_ptt_mode(&settings.ptt_mode).to_string();
    settings
}

fn load_json_or_backup<T: for<'de> Deserialize<'de>>(path: &Path) -> Option<T> {
    let body = match std::fs::read_to_string(path) {
        Ok(body) => body,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return None,
        Err(error) => {
            eprintln!("[storage] read {} failed: {error}", path.display());
            return None;
        }
    };
    match serde_json::from_str(&body) {
        Ok(value) => Some(value),
        Err(error) => {
            let backup = path.with_extension(format!(
                "{}.corrupt",
                path.extension().and_then(|v| v.to_str()).unwrap_or("json")
            ));
            if let Err(rename_error) = std::fs::rename(path, &backup) {
                eprintln!(
                    "[storage] invalid {} ({error}); backup failed: {rename_error}",
                    path.display()
                );
            } else {
                eprintln!(
                    "[storage] invalid {} ({error}); preserved as {}",
                    path.display(),
                    backup.display()
                );
            }
            None
        }
    }
}

fn atomic_write_private(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;

    let tmp = path.with_extension(format!(
        "{}.tmp",
        path.extension().and_then(|v| v.to_str()).unwrap_or("data")
    ));
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .truncate(true)
        .write(true)
        .mode(0o600)
        .open(&tmp)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    std::fs::rename(&tmp, path)?;
    std::fs::set_permissions(path, std::os::unix::fs::PermissionsExt::from_mode(0o600))?;
    Ok(())
}

fn load_or_create_client_cert(dir: &Path) -> (String, String) {
    let cert_path = dir.join("client.crt");
    let key_path = dir.join("client.key");
    if let (Ok(cert), Ok(key)) = (std::fs::read_to_string(&cert_path), std::fs::read_to_string(&key_path))
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&key_path, std::fs::Permissions::from_mode(0o600));
        return (cert, key);
    }
    let key_pair = rcgen::KeyPair::generate().expect("generate client key");
    let params = rcgen::CertificateParams::new(vec!["mumbleut".to_string()])
        .expect("certificate params");
    let cert = params
        .self_signed(&key_pair)
        .expect("self-signed client certificate");
    let cert = cert.pem();
    let key = key_pair.serialize_pem();
    let _ = atomic_write_private(&cert_path, cert.as_bytes());
    let _ = atomic_write_private(&key_path, key.as_bytes());
    (cert, key)
}

fn seed_mock(inner: &mut Inner) {
    inner.channels.clear();
    inner.users.clear();
    inner.channels.insert(
        0,
        ChannelState {
            channel_id: 0,
            parent: None,
            name: Some("Root".into()),
            description: Some("大厅".into()),
            ..ChannelState::default()
        },
    );
    inner.channels.insert(
        1,
        ChannelState {
            channel_id: 1,
            parent: Some(0),
            name: Some("General".into()),
            description: Some("闲聊".into()),
            ..ChannelState::default()
        },
    );
    inner.channels.insert(
        2,
        ChannelState {
            channel_id: 2,
            parent: Some(0),
            name: Some("AFK".into()),
            ..ChannelState::default()
        },
    );
    inner.users.insert(
        1,
        UserState {
            session: Some(1),
            name: Some("phablet".into()),
            channel_id: Some(0),
            ..UserState::default()
        },
    );
    inner.users.insert(
        2,
        UserState {
            session: Some(2),
            name: Some("alice".into()),
            channel_id: Some(1),
            ..UserState::default()
        },
    );
    inner.users.insert(
        3,
        UserState {
            session: Some(3),
            name: Some("bob".into()),
            channel_id: Some(1),
            self_mute: Some(true),
            ..UserState::default()
        },
    );
    inner.session = 1;
    inner.current_channel = 0;
    inner.chat = vec![ChatLine {
        actor: "alice".into(),
        message: "欢迎来到演示服务器".into(),
        ts: now_secs(),
    }];
    if inner.bookmarks.is_empty() {
        inner.bookmarks.push(ServerBookmark {
            id: "mock".into(),
            name: "本地演示".into(),
            host: "127.0.0.1".into(),
            port: 64738,
            username: "phablet".into(),
            password: String::new(),
            tokens: String::new(),
            fingerprint: String::new(),
        });
    }
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn strip_html(input: &str) -> String {
    let mut out = String::new();
    let mut in_tag = false;
    for ch in input.chars() {
        match ch {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => out.push(ch),
            _ => {}
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp_app() -> (App, PathBuf) {
        let dir = std::env::temp_dir().join(format!("mumbleut-{}", uuid::Uuid::new_v4()));
        (App::open(dir.clone(), true), dir)
    }

    #[test]
    fn mock_snapshot_has_tree_and_chat() {
        let (app, dir) = tmp_app();
        app.connect("mock").unwrap();
        let snap = app.snapshot();
        assert_eq!(snap["status"], "connected");
        assert!(snap["channels"].as_array().unwrap().len() >= 3);
        assert!(!snap["chat"].as_array().unwrap().is_empty());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn bookmarks_persist_across_open() {
        let (app, dir) = tmp_app();
        let mut bookmark = ServerBookmark::new();
        bookmark.name = "Home".into();
        bookmark.host = "voice.example".into();
        let saved = app.upsert_bookmark(bookmark);
        drop(app);
        let app2 = App::open(dir.clone(), false);
        let found = app2
            .bookmarks()
            .into_iter()
            .find(|item| item.id == saved.id)
            .unwrap();
        assert_eq!(found.host, "voice.example");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn join_and_mute_update_mock_user() {
        let (app, dir) = tmp_app();
        app.connect("mock").unwrap();
        app.join(1);
        app.set_self_mute(true);
        let snap = app.snapshot();
        assert_eq!(snap["currentChannel"], 1);
        assert_eq!(snap["selfMute"], true);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn patch_settings_supports_continuous_mode_and_normalizes_unknown() {
        let (app, dir) = tmp_app();
        app.patch_settings(&serde_json::json!({ "pttMode": "continuous" }));
        assert_eq!(app.snapshot()["pttMode"], "continuous");
        app.patch_settings(&serde_json::json!({ "pttMode": "vad" }));
        assert_eq!(app.snapshot()["pttMode"], "vad");
        app.patch_settings(&serde_json::json!({ "pttMode": "bogus" }));
        assert_eq!(app.snapshot()["pttMode"], "ptt");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn partial_channel_update_preserves_tree_and_accepts_explicit_defaults() {
        let (app, dir) = tmp_app();
        app.handle_event(Event::ChannelState(ChannelState {
            channel_id: 8, parent: Some(2), name: Some("Meeting".into()),
            temporary: Some(true), position: Some(3), ..ChannelState::default()
        }));
        let patch = ChannelState {
            channel_id: 8, description: Some("agenda".into()),
            temporary: Some(false), position: Some(0), ..ChannelState::default()
        };
        app.handle_event(Event::ChannelState(ChannelState::decode(&patch.encode())));
        let inner = app.inner.lock().unwrap();
        let channel = &inner.channels[&8];
        assert_eq!((channel.parent, channel.name.as_deref()), (Some(2), Some("Meeting")));
        assert_eq!(channel.description.as_deref(), Some("agenda"));
        assert_eq!((channel.temporary, channel.position), (Some(false), Some(0)));
        drop(inner);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn server_sync_applies_our_earlier_user_state() {
        let (app, dir) = tmp_app();
        app.inner.lock().unwrap().status = ConnStatus::Connecting;
        app.handle_event(Event::UserState(UserState {
            session: Some(42), channel_id: Some(7), self_mute: Some(true),
            self_deaf: Some(true), ..UserState::default()
        }));
        app.handle_event(Event::Connected { session: 42, welcome: String::new(), max_bandwidth: 0 });
        let snap = app.snapshot();
        assert_eq!(snap["currentChannel"], 7);
        assert_eq!(snap["selfMute"], true);
        assert_eq!(snap["selfDeaf"], true);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn html_stripped_from_chat() {
        assert_eq!(strip_html("<b>hi</b> there"), "hi there");
    }

    #[test]
    fn updating_bookmark_preserves_trusted_fingerprint() {
        let (app, dir) = tmp_app();
        let mut bookmark = ServerBookmark::new();
        bookmark.name = "Home".into();
        bookmark.host = "voice.example".into();
        bookmark.fingerprint = "a".repeat(64);
        let saved = app.upsert_bookmark(bookmark);

        let mut edited = saved.clone();
        edited.name = "Renamed".into();
        edited.fingerprint.clear();
        let edited = app.upsert_bookmark(edited);
        assert_eq!(edited.fingerprint, "a".repeat(64));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn stale_connection_event_cannot_disconnect_current_generation() {
        let (app, dir) = tmp_app();
        {
            let mut inner = app.inner.lock().unwrap();
            inner.generation = 7;
            inner.status = ConnStatus::Connected;
        }
        app.handle_event_generation(
            6,
            Event::Disconnected {
                reason: "old connection".into(),
            },
        );
        assert_eq!(app.snapshot()["status"], "connected");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn untrusted_cert_survives_followup_disconnect() {
        let (app, dir) = tmp_app();
        app.handle_event(Event::UntrustedCertificate {
            fingerprint_sha256: "abc".into(),
            fingerprint_sha1: "def".into(),
        });
        app.handle_event(Event::Disconnected {
            reason: "untrusted certificate".into(),
        });
        let snap = app.snapshot();
        assert_eq!(snap["status"], "untrusted");
        assert_eq!(snap["pendingCert"]["sha256"], "abc");
        let _ = std::fs::remove_dir_all(dir);
    }
}
