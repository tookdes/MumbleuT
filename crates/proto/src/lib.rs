//! Hand-written subset of the Mumble protobuf + UDP voice framing.
//!
//! Wire types follow `Mumble.proto` in mumble-voip/mumble. TCP packets are
//! `[u16 type BE][u32 length BE][payload]`. UDPTunnel (type 1) carries a raw
//! UDP voice/ping datagram rather than a protobuf message.

mod pb;
mod tcp;
mod udp;

pub use pb::{decode_fields, encode_bool, encode_bytes, encode_string, encode_varint_field, Field};
pub use tcp::{decode_tcp_frame, encode_tcp_frame, TcpMessage, TCP_HEADER_LEN};
pub use udp::{
    decode_udp, encode_udp_ping, encode_udp_ping_legacy, encode_udp_voice, encode_udp_voice_legacy,
    encode_udp_voice_proto, UdpPacket, UDP_TYPE_OPUS, UDP_TYPE_PING,
};

pub const PROTOCOL_VERSION_V1: u32 = (1 << 16) | (5 << 8);
pub const PROTOCOL_VERSION_V2: u64 = (1u64 << 48) | (5u64 << 32);

pub const MSG_VERSION: u16 = 0;
pub const MSG_UDP_TUNNEL: u16 = 1;
pub const MSG_AUTHENTICATE: u16 = 2;
pub const MSG_PING: u16 = 3;
pub const MSG_REJECT: u16 = 4;
pub const MSG_SERVER_SYNC: u16 = 5;
pub const MSG_CHANNEL_REMOVE: u16 = 6;
pub const MSG_CHANNEL_STATE: u16 = 7;
pub const MSG_USER_REMOVE: u16 = 8;
pub const MSG_USER_STATE: u16 = 9;
pub const MSG_TEXT_MESSAGE: u16 = 11;
pub const MSG_PERMISSION_DENIED: u16 = 12;
pub const MSG_CODEC_VERSION: u16 = 13;
pub const MSG_CRYPT_SETUP: u16 = 15;
pub const MSG_SERVER_CONFIG: u16 = 24;
pub const MSG_SUGGEST_CONFIG: u16 = 25;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Version {
    pub version_v1: u32,
    pub version_v2: u64,
    pub release: String,
    pub os: String,
    pub os_version: String,
}

impl Version {
    pub fn client() -> Self {
        Self {
            version_v1: PROTOCOL_VERSION_V1,
            version_v2: PROTOCOL_VERSION_V2,
            release: "MumbleuT 0.1.0".into(),
            os: "Ubuntu Touch".into(),
            os_version: "16.04".into(),
        }
    }

    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::new();
        encode_varint_field(1, self.version_v1 as u64, &mut out);
        encode_string(2, &self.release, &mut out);
        encode_string(3, &self.os, &mut out);
        encode_string(4, &self.os_version, &mut out);
        encode_varint_field(5, self.version_v2, &mut out);
        out
    }

    pub fn decode(buf: &[u8]) -> Self {
        let mut msg = Self {
            version_v1: 0,
            version_v2: 0,
            release: String::new(),
            os: String::new(),
            os_version: String::new(),
        };
        for field in decode_fields(buf) {
            match field.number {
                1 => msg.version_v1 = field.varint() as u32,
                2 => msg.release = field.string(),
                3 => msg.os = field.string(),
                4 => msg.os_version = field.string(),
                5 => msg.version_v2 = field.varint(),
                _ => {}
            }
        }
        msg
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Authenticate {
    pub username: String,
    pub password: String,
    pub tokens: Vec<String>,
    pub opus: bool,
}

impl Authenticate {
    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::new();
        encode_string(1, &self.username, &mut out);
        if !self.password.is_empty() {
            encode_string(2, &self.password, &mut out);
        }
        for token in &self.tokens {
            encode_string(3, token, &mut out);
        }
        encode_bool(5, self.opus, &mut out);
        out
    }

    pub fn decode(buf: &[u8]) -> Self {
        let mut msg = Self::default();
        for field in decode_fields(buf) {
            match field.number {
                1 => msg.username = field.string(),
                2 => msg.password = field.string(),
                3 => msg.tokens.push(field.string()),
                5 => msg.opus = field.varint() != 0,
                _ => {}
            }
        }
        msg
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Ping {
    pub timestamp: u64,
    pub good: u32,
    pub late: u32,
    pub lost: u32,
    pub resync: u32,
    pub udp_packets: u32,
    pub tcp_packets: u32,
}

impl Ping {
    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::new();
        encode_varint_field(1, self.timestamp, &mut out);
        encode_varint_field(2, self.good as u64, &mut out);
        encode_varint_field(3, self.late as u64, &mut out);
        encode_varint_field(4, self.lost as u64, &mut out);
        encode_varint_field(5, self.resync as u64, &mut out);
        encode_varint_field(6, self.udp_packets as u64, &mut out);
        encode_varint_field(7, self.tcp_packets as u64, &mut out);
        out
    }

    pub fn decode(buf: &[u8]) -> Self {
        let mut msg = Self::default();
        for field in decode_fields(buf) {
            match field.number {
                1 => msg.timestamp = field.varint(),
                2 => msg.good = field.varint() as u32,
                3 => msg.late = field.varint() as u32,
                4 => msg.lost = field.varint() as u32,
                5 => msg.resync = field.varint() as u32,
                6 => msg.udp_packets = field.varint() as u32,
                7 => msg.tcp_packets = field.varint() as u32,
                _ => {}
            }
        }
        msg
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Reject {
    pub kind: u32,
    pub reason: String,
}

impl Reject {
    pub fn decode(buf: &[u8]) -> Self {
        let mut msg = Self::default();
        for field in decode_fields(buf) {
            match field.number {
                1 => msg.kind = field.varint() as u32,
                2 => msg.reason = field.string(),
                _ => {}
            }
        }
        msg
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ServerSync {
    pub session: u32,
    pub max_bandwidth: u32,
    pub welcome_text: String,
    pub permissions: u64,
}

impl ServerSync {
    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::new();
        encode_varint_field(1, self.session as u64, &mut out);
        encode_varint_field(2, self.max_bandwidth as u64, &mut out);
        encode_string(3, &self.welcome_text, &mut out);
        encode_varint_field(4, self.permissions, &mut out);
        out
    }

    pub fn decode(buf: &[u8]) -> Self {
        let mut msg = Self::default();
        for field in decode_fields(buf) {
            match field.number {
                1 => msg.session = field.varint() as u32,
                2 => msg.max_bandwidth = field.varint() as u32,
                3 => msg.welcome_text = field.string(),
                4 => msg.permissions = field.varint(),
                _ => {}
            }
        }
        msg
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ChannelState {
    pub channel_id: u32,
    pub parent: Option<u32>,
    pub name: Option<String>,
    pub description: Option<String>,
    pub temporary: Option<bool>,
    pub position: Option<i32>,
}

impl ChannelState {
    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::new();
        encode_varint_field(1, self.channel_id as u64, &mut out);
        if let Some(parent) = self.parent {
            encode_varint_field(2, parent as u64, &mut out);
        }
        if let Some(name) = &self.name {
            encode_string(3, name, &mut out);
        }
        if let Some(description) = &self.description {
            encode_string(5, description, &mut out);
        }
        if let Some(temporary) = self.temporary {
            encode_bool(8, temporary, &mut out);
        }
        if let Some(position) = self.position {
            // Mumble.proto declares position as int32 (not sint32), so negative
            // values use protobuf's sign-extended varint representation.
            encode_varint_field(9, position as i64 as u64, &mut out);
        }
        out
    }

    pub fn decode(buf: &[u8]) -> Self {
        let mut msg = Self::default();
        for field in decode_fields(buf) {
            match field.number {
                1 => msg.channel_id = field.varint() as u32,
                2 => msg.parent = Some(field.varint() as u32),
                3 => msg.name = Some(field.string()),
                5 => msg.description = Some(field.string()),
                8 => msg.temporary = Some(field.varint() != 0),
                9 => msg.position = Some(field.varint() as u32 as i32),
                _ => {}
            }
        }
        msg
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ChannelRemove {
    pub channel_id: u32,
}

impl ChannelRemove {
    pub fn decode(buf: &[u8]) -> Self {
        let mut msg = Self::default();
        for field in decode_fields(buf) {
            if field.number == 1 {
                msg.channel_id = field.varint() as u32;
            }
        }
        msg
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct UserState {
    pub session: Option<u32>,
    pub actor: Option<u32>,
    pub name: Option<String>,
    pub user_id: Option<u32>,
    pub channel_id: Option<u32>,
    pub mute: Option<bool>,
    pub deaf: Option<bool>,
    pub suppress: Option<bool>,
    pub self_mute: Option<bool>,
    pub self_deaf: Option<bool>,
    pub comment: Option<String>,
    pub hash: Option<String>,
    pub recording: Option<bool>,
}

impl UserState {
    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::new();
        if let Some(session) = self.session {
            encode_varint_field(1, session as u64, &mut out);
        }
        if let Some(actor) = self.actor {
            encode_varint_field(2, actor as u64, &mut out);
        }
        if let Some(name) = &self.name {
            encode_string(3, name, &mut out);
        }
        if let Some(user_id) = self.user_id {
            encode_varint_field(4, user_id as u64, &mut out);
        }
        if let Some(channel_id) = self.channel_id {
            encode_varint_field(5, channel_id as u64, &mut out);
        }
        if let Some(mute) = self.mute {
            encode_bool(6, mute, &mut out);
        }
        if let Some(deaf) = self.deaf {
            encode_bool(7, deaf, &mut out);
        }
        if let Some(suppress) = self.suppress {
            encode_bool(8, suppress, &mut out);
        }
        if let Some(self_mute) = self.self_mute {
            encode_bool(9, self_mute, &mut out);
        }
        if let Some(self_deaf) = self.self_deaf {
            encode_bool(10, self_deaf, &mut out);
        }
        if let Some(comment) = &self.comment {
            encode_string(14, comment, &mut out);
        }
        if let Some(hash) = &self.hash {
            encode_string(15, hash, &mut out);
        }
        if let Some(recording) = self.recording {
            encode_bool(19, recording, &mut out);
        }
        out
    }

    pub fn decode(buf: &[u8]) -> Self {
        let mut msg = Self::default();
        for field in decode_fields(buf) {
            match field.number {
                1 => msg.session = Some(field.varint() as u32),
                2 => msg.actor = Some(field.varint() as u32),
                3 => msg.name = Some(field.string()),
                4 => msg.user_id = Some(field.varint() as u32),
                5 => msg.channel_id = Some(field.varint() as u32),
                6 => msg.mute = Some(field.varint() != 0),
                7 => msg.deaf = Some(field.varint() != 0),
                8 => msg.suppress = Some(field.varint() != 0),
                9 => msg.self_mute = Some(field.varint() != 0),
                10 => msg.self_deaf = Some(field.varint() != 0),
                14 => msg.comment = Some(field.string()),
                15 => msg.hash = Some(field.string()),
                19 => msg.recording = Some(field.varint() != 0),
                _ => {}
            }
        }
        msg
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct UserRemove {
    pub session: u32,
    pub actor: Option<u32>,
    pub reason: String,
    pub ban: bool,
}

impl UserRemove {
    pub fn decode(buf: &[u8]) -> Self {
        let mut msg = Self::default();
        for field in decode_fields(buf) {
            match field.number {
                1 => msg.session = field.varint() as u32,
                2 => msg.actor = Some(field.varint() as u32),
                3 => msg.reason = field.string(),
                4 => msg.ban = field.varint() != 0,
                _ => {}
            }
        }
        msg
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TextMessage {
    pub actor: Option<u32>,
    pub sessions: Vec<u32>,
    pub channel_ids: Vec<u32>,
    pub tree_ids: Vec<u32>,
    pub message: String,
}

impl TextMessage {
    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::new();
        if let Some(actor) = self.actor {
            encode_varint_field(1, actor as u64, &mut out);
        }
        for session in &self.sessions {
            encode_varint_field(2, *session as u64, &mut out);
        }
        for channel in &self.channel_ids {
            encode_varint_field(3, *channel as u64, &mut out);
        }
        for tree in &self.tree_ids {
            encode_varint_field(4, *tree as u64, &mut out);
        }
        encode_string(5, &self.message, &mut out);
        out
    }

    pub fn decode(buf: &[u8]) -> Self {
        let mut msg = Self::default();
        for field in decode_fields(buf) {
            match field.number {
                1 => msg.actor = Some(field.varint() as u32),
                2 => msg.sessions.push(field.varint() as u32),
                3 => msg.channel_ids.push(field.varint() as u32),
                4 => msg.tree_ids.push(field.varint() as u32),
                5 => msg.message = field.string(),
                _ => {}
            }
        }
        msg
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CryptSetup {
    pub key: Vec<u8>,
    pub client_nonce: Vec<u8>,
    pub server_nonce: Vec<u8>,
}

impl CryptSetup {
    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::new();
        if !self.key.is_empty() {
            encode_bytes(1, &self.key, &mut out);
        }
        if !self.client_nonce.is_empty() {
            encode_bytes(2, &self.client_nonce, &mut out);
        }
        if !self.server_nonce.is_empty() {
            encode_bytes(3, &self.server_nonce, &mut out);
        }
        out
    }

    pub fn decode(buf: &[u8]) -> Self {
        let mut msg = Self::default();
        for field in decode_fields(buf) {
            match field.number {
                1 => msg.key = field.bytes(),
                2 => msg.client_nonce = field.bytes(),
                3 => msg.server_nonce = field.bytes(),
                _ => {}
            }
        }
        msg
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PermissionDenied {
    pub reason: String,
    pub kind: u32,
}

impl PermissionDenied {
    pub fn decode(buf: &[u8]) -> Self {
        let mut msg = Self::default();
        for field in decode_fields(buf) {
            match field.number {
                4 => msg.reason = field.string(),
                5 => msg.kind = field.varint() as u32,
                _ => {}
            }
        }
        msg
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CodecVersion {
    pub alpha: i32,
    pub beta: i32,
    pub prefer_alpha: bool,
    pub opus: bool,
}

impl CodecVersion {
    pub fn decode(buf: &[u8]) -> Self {
        let mut msg = Self {
            prefer_alpha: true,
            ..Self::default()
        };
        for field in decode_fields(buf) {
            match field.number {
                1 => msg.alpha = field.varint() as i32,
                2 => msg.beta = field.varint() as i32,
                3 => msg.prefer_alpha = field.varint() != 0,
                4 => msg.opus = field.varint() != 0,
                _ => {}
            }
        }
        msg
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ControlMessage {
    Version(Version),
    UdpTunnel(Vec<u8>),
    Authenticate(Authenticate),
    Ping(Ping),
    Reject(Reject),
    ServerSync(ServerSync),
    ChannelRemove(ChannelRemove),
    ChannelState(ChannelState),
    UserRemove(UserRemove),
    UserState(UserState),
    TextMessage(TextMessage),
    PermissionDenied(PermissionDenied),
    CodecVersion(CodecVersion),
    CryptSetup(CryptSetup),
    ServerConfig,
    SuggestConfig,
    Unknown { typ: u16, payload: Vec<u8> },
}

impl ControlMessage {
    pub fn from_tcp(msg: TcpMessage) -> Self {
        match msg.typ {
            MSG_VERSION => Self::Version(Version::decode(&msg.payload)),
            MSG_UDP_TUNNEL => Self::UdpTunnel(msg.payload),
            MSG_AUTHENTICATE => Self::Authenticate(Authenticate::decode(&msg.payload)),
            MSG_PING => Self::Ping(Ping::decode(&msg.payload)),
            MSG_REJECT => Self::Reject(Reject::decode(&msg.payload)),
            MSG_SERVER_SYNC => Self::ServerSync(ServerSync::decode(&msg.payload)),
            MSG_CHANNEL_REMOVE => Self::ChannelRemove(ChannelRemove::decode(&msg.payload)),
            MSG_CHANNEL_STATE => Self::ChannelState(ChannelState::decode(&msg.payload)),
            MSG_USER_REMOVE => Self::UserRemove(UserRemove::decode(&msg.payload)),
            MSG_USER_STATE => Self::UserState(UserState::decode(&msg.payload)),
            MSG_TEXT_MESSAGE => Self::TextMessage(TextMessage::decode(&msg.payload)),
            MSG_PERMISSION_DENIED => {
                Self::PermissionDenied(PermissionDenied::decode(&msg.payload))
            }
            MSG_CODEC_VERSION => Self::CodecVersion(CodecVersion::decode(&msg.payload)),
            MSG_CRYPT_SETUP => Self::CryptSetup(CryptSetup::decode(&msg.payload)),
            MSG_SERVER_CONFIG => Self::ServerConfig,
            MSG_SUGGEST_CONFIG => Self::SuggestConfig,
            other => Self::Unknown {
                typ: other,
                payload: msg.payload,
            },
        }
    }

    pub fn to_tcp(&self) -> TcpMessage {
        match self {
            Self::Version(v) => TcpMessage::new(MSG_VERSION, v.encode()),
            Self::UdpTunnel(p) => TcpMessage::new(MSG_UDP_TUNNEL, p.clone()),
            Self::Authenticate(v) => TcpMessage::new(MSG_AUTHENTICATE, v.encode()),
            Self::Ping(v) => TcpMessage::new(MSG_PING, v.encode()),
            Self::ServerSync(v) => TcpMessage::new(MSG_SERVER_SYNC, v.encode()),
            Self::ChannelState(v) => TcpMessage::new(MSG_CHANNEL_STATE, v.encode()),
            Self::UserState(v) => TcpMessage::new(MSG_USER_STATE, v.encode()),
            Self::TextMessage(v) => TcpMessage::new(MSG_TEXT_MESSAGE, v.encode()),
            Self::CryptSetup(v) => TcpMessage::new(MSG_CRYPT_SETUP, v.encode()),
            Self::Reject(_)
            | Self::ChannelRemove(_)
            | Self::UserRemove(_)
            | Self::PermissionDenied(_)
            | Self::CodecVersion(_)
            | Self::ServerConfig
            | Self::SuggestConfig
            | Self::Unknown { .. } => TcpMessage::new(MSG_PING, Ping::default().encode()),
        }
    }
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_roundtrip() {
        let original = Version::client();
        let decoded = Version::decode(&original.encode());
        assert_eq!(original, decoded);
        assert_eq!(decoded.version_v1, PROTOCOL_VERSION_V1);
    }

    #[test]
    fn authenticate_roundtrip_with_tokens() {
        let original = Authenticate {
            username: "alice".into(),
            password: "secret".into(),
            tokens: vec!["mod".into(), "hidden".into()],
            opus: true,
        };
        assert_eq!(original, Authenticate::decode(&original.encode()));
    }

    #[test]
    fn channel_and_user_state_roundtrip() {
        let channel = ChannelState {
            channel_id: 3,
            parent: Some(0),
            name: Some("Root".into()),
            description: Some("lobby".into()),
            temporary: Some(false),
            position: Some(-2),
        };
        assert_eq!(channel, ChannelState::decode(&channel.encode()));

        let user = UserState {
            session: Some(9),
            name: Some("bob".into()),
            channel_id: Some(3),
            self_mute: Some(true),
            self_deaf: Some(false),
            ..UserState::default()
        };
        let decoded = UserState::decode(&user.encode());
        assert_eq!(decoded.session, Some(9));
        assert_eq!(decoded.name.as_deref(), Some("bob"));
        assert_eq!(decoded.self_mute, Some(true));
        assert_eq!(decoded.self_deaf, Some(false));
    }

    #[test]
    fn text_message_and_crypt_setup_roundtrip() {
        let text = TextMessage {
            actor: Some(1),
            channel_ids: vec![0],
            message: "hello <b>world</b>".into(),
            ..TextMessage::default()
        };
        assert_eq!(text, TextMessage::decode(&text.encode()));

        let crypt = CryptSetup {
            key: vec![1; 16],
            client_nonce: vec![2; 16],
            server_nonce: vec![3; 16],
        };
        assert_eq!(crypt, CryptSetup::decode(&crypt.encode()));
    }

    #[test]
    fn tcp_frame_roundtrip() {
        let payload = Version::client().encode();
        let bytes = encode_tcp_frame(MSG_VERSION, &payload);
        let (msg, rest) = decode_tcp_frame(&bytes).unwrap();
        assert!(rest.is_empty());
        assert_eq!(msg.typ, MSG_VERSION);
        assert_eq!(msg.payload, payload);
    }

    #[test]
    fn control_message_from_tcp_unknown_is_preserved() {
        let msg = TcpMessage::new(99, b"xyz".to_vec());
        match ControlMessage::from_tcp(msg) {
            ControlMessage::Unknown { typ, payload } => {
                assert_eq!(typ, 99);
                assert_eq!(payload, b"xyz");
            }
            other => panic!("unexpected {other:?}"),
        }
    }
}
