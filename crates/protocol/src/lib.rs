//! Blocking Mumble control/voice connection. Runs on a dedicated OS thread
//! and talks to the rest of the app through `mpsc` channels.

mod tls;

use mumbleut_crypt::CryptState;
use mumbleut_proto::{
    decode_tcp_frame, decode_udp, encode_tcp_frame, encode_udp_ping, encode_udp_ping_legacy,
    encode_udp_voice, encode_udp_voice_legacy, Authenticate, ControlMessage, CryptSetup, Ping,
    TextMessage, UserState, Version, MSG_PING, MSG_UDP_TUNNEL, PROTOCOL_VERSION_V1,
    PROTOCOL_VERSION_V2,
};
use rustls::pki_types::ServerName;
use rustls::StreamOwned;
use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs, UdpSocket};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{Receiver, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};

static VOICE_IN_COUNT: AtomicU32 = AtomicU32::new(0);
static VOICE_OUT_COUNT: AtomicU32 = AtomicU32::new(0);

pub use tls::{fingerprint_sha1, fingerprint_sha256};

#[derive(Debug, Clone)]
pub struct ConnectOptions {
    pub host: String,
    pub port: u16,
    pub username: String,
    pub password: String,
    pub tokens: Vec<String>,
    pub trusted_fingerprints: Vec<String>,
    pub client_cert_pem: Option<String>,
    pub client_key_pem: Option<String>,
}

#[derive(Debug, Clone)]
pub enum Command {
    Shutdown,
    Join(u32),
    SelfMute(bool),
    SelfDeaf(bool),
    Text { channel_id: u32, message: String },
    Voice {
        opus: Vec<u8>,
        terminator: bool,
        sequence_span: u64,
    },
}

#[derive(Debug, Clone)]
pub enum Event {
    UntrustedCertificate {
        fingerprint_sha256: String,
        fingerprint_sha1: String,
    },
    Connected {
        session: u32,
        welcome: String,
        max_bandwidth: u32,
    },
    Rejected {
        reason: String,
    },
    Disconnected {
        reason: String,
    },
    ChannelState(mumbleut_proto::ChannelState),
    ChannelRemove {
        channel_id: u32,
    },
    UserState(mumbleut_proto::UserState),
    UserRemove {
        session: u32,
    },
    Text(TextMessage),
    Talking {
        session: u32,
        sequence: u64,
        opus: Vec<u8>,
        terminator: bool,
    },
    UdpReady(bool),
    PermissionDenied {
        reason: String,
    },
    Error {
        message: String,
    },
}

enum ConnectError {
    Untrusted { sha256: String, sha1: String },
    Other(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DatagramResult {
    Valid,
    DecryptFailed,
    Invalid,
}

impl From<String> for ConnectError {
    fn from(value: String) -> Self {
        ConnectError::Other(value)
    }
}

impl From<&str> for ConnectError {
    fn from(value: &str) -> Self {
        ConnectError::Other(value.to_string())
    }
}

pub fn run(opts: ConnectOptions, commands: Receiver<Command>, events: Sender<Event>) {
    #[allow(deprecated)]
    let _ = rustls::crypto::ring::default_provider().install_default();
    eprintln!(
        "[mumble] connecting to {}:{}",
        opts.host, opts.port
    );
    match run_inner(opts, &commands, &events) {
        Ok(()) => {
            let _ = events.send(Event::Disconnected {
                reason: "disconnected".into(),
            });
        }
        Err(ConnectError::Untrusted { sha256, sha1 }) => {
            eprintln!("[mumble] untrusted certificate sha256={sha256}");
            let _ = events.send(Event::UntrustedCertificate {
                fingerprint_sha256: sha256,
                fingerprint_sha1: sha1,
            });
        }
        Err(ConnectError::Other(err)) => {
            eprintln!("[mumble] connect failed: {err}");
            let _ = events.send(Event::Disconnected { reason: err });
        }
    }
}

fn run_inner(
    opts: ConnectOptions,
    commands: &Receiver<Command>,
    events: &Sender<Event>,
) -> Result<(), ConnectError> {
    let addr = (opts.host.as_str(), opts.port)
        .to_socket_addrs()
        .map_err(|e| format!("resolve {}:{}: {e}", opts.host, opts.port))?
        .next()
        .ok_or_else(|| format!("no addresses for {}", opts.host))?;
    eprintln!("[mumble] tcp {}:{}", addr.ip(), addr.port());
    let tcp = TcpStream::connect_timeout(&addr, Duration::from_secs(12))
        .map_err(|e| format!("tcp connect: {e}"))?;
    tcp.set_nodelay(true).ok();
    tcp.set_read_timeout(Some(Duration::from_secs(12))).ok();
    tcp.set_write_timeout(Some(Duration::from_secs(8))).ok();

    let is_ip = opts.host.parse::<std::net::IpAddr>().is_ok();
    let verifier = Arc::new(tls::TofuVerifier::new(opts.trusted_fingerprints.clone()));
    let config = tls::client_config(
        verifier.clone(),
        opts.client_cert_pem.as_deref(),
        opts.client_key_pem.as_deref(),
        !is_ip,
    )?;
    let server_name = tls_server_name(&opts.host)?;
    let conn = rustls::ClientConnection::new(config, server_name)
        .map_err(|e| format!("tls client: {e}"))?;
    let mut stream = StreamOwned::new(conn, tcp);

    if let Err(err) = write_msg(
        &mut stream,
        mumbleut_proto::MSG_VERSION,
        &Version::client().encode(),
    ) {
        if let Some((sha256, sha1)) = verifier.pending() {
            return Err(ConnectError::Untrusted { sha256, sha1 });
        }
        return Err(ConnectError::Other(err));
    }
    eprintln!("[mumble] tls handshake ok, sending authenticate");
    let auth = Authenticate {
        username: opts.username.clone(),
        password: opts.password.clone(),
        tokens: opts.tokens.clone(),
        opus: true,
    };
    write_msg(&mut stream, mumbleut_proto::MSG_AUTHENTICATE, &auth.encode())?;
    // The TLS handshake has completed. From here on use a short control read
    // timeout so Shutdown/reconnect cannot block behind the initial 12 s timeout.
    stream
        .sock
        .set_read_timeout(Some(Duration::from_millis(200)))
        .ok();

    let udp = UdpSocket::bind("0.0.0.0:0").map_err(|e| format!("udp bind: {e}"))?;
    udp.connect(addr).ok();
    udp.set_nonblocking(true).ok();

    let mut crypt: Option<CryptState> = None;
    let mut session = 0u32;
    let mut _current_channel = 0u32;
    let mut connected = false;
    let mut udp_ok = false;
    let mut legacy_udp = false;
    let mut last_udp_probe: Option<Instant> = None;
    let mut last_udp_rx: Option<Instant> = None;
    let mut udp_decrypt_failures = 0u8;
    let mut last_resync_request: Option<Instant> = None;
    let mut buf = Vec::new();
    let mut tmp = [0u8; 8192];
    let connection_started = Instant::now();
    let mut last_ping = Instant::now();
    let mut voice_seq = 0u64;
    let mut self_mute = false;
    let mut self_deaf = false;

    loop {
        match stream.read(&mut tmp) {
            Ok(0) => return Err("server closed the connection".into()),
            Ok(n) => buf.extend_from_slice(&tmp[..n]),
            Err(err)
                if err.kind() == std::io::ErrorKind::WouldBlock
                    || err.kind() == std::io::ErrorKind::TimedOut => {}
            Err(err) => return Err(format!("tls read: {err}").into()),
        }

        while let Some((frame, rest)) = decode_tcp_frame(&buf) {
            if frame.typ == u16::MAX {
                return Err("oversize control frame".into());
            }
            let payload = frame.payload.clone();
            let typ = frame.typ;
            buf = rest.to_vec();
            if typ == MSG_UDP_TUNNEL {
                // UDPTunnel is already protected by TLS. Its payload is the
                // raw audio packet and must not be passed through OCB.
                let _ = handle_voice_datagram(&payload, true, &mut crypt, events);
                continue;
            }
            match ControlMessage::from_tcp(mumbleut_proto::TcpMessage::new(typ, payload)) {
                ControlMessage::Reject(reject) => {
                    let reason = if reject.reason.is_empty() {
                        format!("rejected ({})", reject.kind)
                    } else {
                        reject.reason
                    };
                    let _ = events.send(Event::Rejected {
                        reason: reason.clone(),
                    });
                    return Err(reason.into());
                }
                ControlMessage::CryptSetup(setup) => {
                    if !setup.key.is_empty() {
                        if let Some(state) = CryptState::from_setup(
                            &setup.key,
                            &setup.client_nonce,
                            &setup.server_nonce,
                        ) {
                            crypt = Some(state);
                            if udp_ok {
                                udp_ok = false;
                                let _ = events.send(Event::UdpReady(false));
                            }
                            last_udp_probe = None;
                            last_udp_rx = None;
                            udp_decrypt_failures = 0;
                            last_resync_request = None;
                        } else {
                            let message = "invalid full CryptSetup from server".to_string();
                            eprintln!("[mumble] {message}");
                            let _ = events.send(Event::Error { message });
                        }
                    } else if !setup.server_nonce.is_empty() {
                        let resynced = match crypt.as_mut() {
                            Some(state) => state.set_server_nonce(&setup.server_nonce),
                            None => false,
                        };
                        if resynced {
                            eprintln!("[mumble] UDP decrypt nonce resynchronized");
                            // Give the new nonce a fresh receive window. Clearing
                            // this to None would make the timeout path fire on
                            // the very next loop while udp_ok is still true.
                            last_udp_rx = Some(Instant::now());
                            udp_decrypt_failures = 0;
                        } else {
                            let message = "invalid server nonce in CryptSetup".to_string();
                            eprintln!("[mumble] {message}");
                            let _ = events.send(Event::Error { message });
                        }
                    } else if setup.client_nonce.is_empty() {
                        // Empty CryptSetup means the server wants our current
                        // client/encrypt nonce so it can resynchronize.
                        if let Some(state) = crypt.as_ref() {
                            let reply = CryptSetup {
                                client_nonce: state.client_nonce().to_vec(),
                                ..CryptSetup::default()
                            };
                            write_msg(
                                &mut stream,
                                mumbleut_proto::MSG_CRYPT_SETUP,
                                &reply.encode(),
                            )?;
                        }
                    }
                }
                ControlMessage::ChannelState(ch) => {
                    let _ = events.send(Event::ChannelState(ch));
                }
                ControlMessage::ChannelRemove(ch) => {
                    let _ = events.send(Event::ChannelRemove {
                        channel_id: ch.channel_id,
                    });
                }
                ControlMessage::UserState(user) => {
                    if user.session == Some(session) {
                        if let Some(channel) = user.channel_id {
                            _current_channel = channel;
                        }
                        if let Some(v) = user.self_mute {
                            self_mute = v;
                        }
                        if let Some(v) = user.self_deaf {
                            self_deaf = v;
                        }
                    }
                    let _ = events.send(Event::UserState(user));
                }
                ControlMessage::UserRemove(user) => {
                    let _ = events.send(Event::UserRemove {
                        session: user.session,
                    });
                }
                ControlMessage::ServerSync(sync) => {
                    session = sync.session;
                    connected = true;
                    eprintln!(
                        "[mumble] server sync session={} bandwidth={}",
                        sync.session, sync.max_bandwidth
                    );
                    if !udp_ok {
                        let _ = events.send(Event::UdpReady(false));
                    }
                    let _ = events.send(Event::Connected {
                        session: sync.session,
                        welcome: sync.welcome_text,
                        max_bandwidth: sync.max_bandwidth,
                    });
                }
                ControlMessage::TextMessage(text) => {
                    let _ = events.send(Event::Text(text));
                }
                ControlMessage::PermissionDenied(denied) => {
                    let _ = events.send(Event::PermissionDenied {
                        reason: denied.reason,
                    });
                }
                ControlMessage::Version(version) => {
                    legacy_udp = !supports_protobuf_udp(&version);
                    eprintln!(
                        "[mumble] server version v1=0x{:08x} v2=0x{:016x}; UDP format={}",
                        version.version_v1,
                        version.version_v2,
                        if legacy_udp { "legacy" } else { "protobuf" }
                    );
                }
                ControlMessage::Ping(_)
                | ControlMessage::CodecVersion(_)
                | ControlMessage::ServerConfig
                | ControlMessage::SuggestConfig
                | ControlMessage::Authenticate(_)
                | ControlMessage::UdpTunnel(_)
                | ControlMessage::Unknown { .. } => {}
            }
        }

        if connected {
            // Keep the TCP wait short so UDP voice is serviced every few ms
            // instead of piling up behind a 200 ms control read.
            stream
                .sock
                .set_read_timeout(Some(Duration::from_millis(5)))
                .ok();
        }

        if buf.len() > 8 * 1024 * 1024 {
            return Err("control buffer overflow".into());
        }

        let mut udp_buf = [0u8; 1024];
        // Drain a bounded burst. This prevents sustained UDP traffic from
        // starving control messages and locally generated voice commands.
        for _ in 0..64 {
            match udp.recv(&mut udp_buf) {
                Ok(n) if n > 0 => {
                    match handle_voice_datagram(&udp_buf[..n], false, &mut crypt, events) {
                        DatagramResult::Valid => {
                            udp_decrypt_failures = 0;
                            last_udp_rx = Some(Instant::now());
                            if !udp_ok {
                                eprintln!("[mumble] udp path up ({n} bytes)");
                                udp_ok = true;
                                let _ = events.send(Event::UdpReady(true));
                            }
                        }
                        DatagramResult::DecryptFailed => {
                            udp_decrypt_failures = udp_decrypt_failures.saturating_add(1);
                            let resync_allowed = last_resync_request
                                .map(|t| t.elapsed() >= Duration::from_secs(5))
                                .unwrap_or(true);
                            if udp_decrypt_failures >= 5 && resync_allowed {
                                eprintln!(
                                    "[mumble] {} consecutive UDP decrypt failures; requesting nonce resync",
                                    udp_decrypt_failures
                                );
                                write_msg(
                                    &mut stream,
                                    mumbleut_proto::MSG_CRYPT_SETUP,
                                    &CryptSetup::default().encode(),
                                )?;
                                last_resync_request = Some(Instant::now());
                                udp_decrypt_failures = 0;
                            }
                        }
                        DatagramResult::Invalid => {}
                    }
                }
                _ => break,
            }
        }

        // Keep probing for the entire connection. This both keeps the NAT
        // mapping alive and allows TCP fallback to recover back to UDP.
        if connected
            && crypt.is_some()
            && last_udp_probe
                .map(|t| t.elapsed() >= Duration::from_millis(500))
                .unwrap_or(true)
        {
            let timestamp = connection_started.elapsed().as_micros() as u64;
            let ping_packet = if legacy_udp {
                encode_udp_ping_legacy(timestamp)
            } else {
                encode_udp_ping(timestamp)
            };
            if let Some(pkt) = crypt
                .as_mut()
                .and_then(|state| state.encrypt(&ping_packet))
            {
                let _ = udp.send(&pkt);
            }
            last_udp_probe = Some(Instant::now());
        }

        if udp_ok
            && last_udp_rx
                .map(|t| t.elapsed() > Duration::from_secs(3))
                .unwrap_or(true)
        {
            eprintln!("[mumble] udp path timed out; falling back to TCP tunnel");
            udp_ok = false;
            let _ = events.send(Event::UdpReady(false));
        }

        if last_ping.elapsed() > Duration::from_secs(5) {
            let ping = Ping {
                timestamp: connection_started.elapsed().as_micros() as u64,
                good: crypt.as_ref().map(|c| c.good).unwrap_or(0),
                late: crypt.as_ref().map(|c| c.late).unwrap_or(0),
                lost: crypt.as_ref().map(|c| c.lost).unwrap_or(0),
                resync: crypt.as_ref().map(|c| c.resync).unwrap_or(0),
                ..Ping::default()
            };
            write_msg(&mut stream, MSG_PING, &ping.encode())?;
            last_ping = Instant::now();
        }

        while let Ok(cmd) = commands.try_recv() {
            match cmd {
                Command::Shutdown => return Ok(()),
                Command::Join(channel_id) => {
                    _current_channel = channel_id;
                    let msg = UserState {
                        session: Some(session),
                        channel_id: Some(channel_id),
                        ..UserState::default()
                    };
                    write_msg(
                        &mut stream,
                        mumbleut_proto::MSG_USER_STATE,
                        &msg.encode(),
                    )?;
                }
                Command::SelfMute(value) => {
                    self_mute = value;
                    let msg = UserState {
                        session: Some(session),
                        self_mute: Some(value),
                        ..UserState::default()
                    };
                    write_msg(
                        &mut stream,
                        mumbleut_proto::MSG_USER_STATE,
                        &msg.encode(),
                    )?;
                }
                Command::SelfDeaf(value) => {
                    self_deaf = value;
                    if value {
                        self_mute = true;
                    }
                    let msg = UserState {
                        session: Some(session),
                        self_deaf: Some(value),
                        self_mute: if value { Some(true) } else { None },
                        ..UserState::default()
                    };
                    write_msg(
                        &mut stream,
                        mumbleut_proto::MSG_USER_STATE,
                        &msg.encode(),
                    )?;
                }
                Command::Text {
                    channel_id,
                    message,
                } => {
                    let msg = TextMessage {
                        channel_ids: vec![channel_id],
                        message,
                        ..TextMessage::default()
                    };
                    write_msg(
                        &mut stream,
                        mumbleut_proto::MSG_TEXT_MESSAGE,
                        &msg.encode(),
                    )?;
                }
                Command::Voice {
                    opus,
                    terminator,
                    sequence_span,
                } => {
                    if self_mute || self_deaf {
                        continue;
                    }
                    let packet = if legacy_udp {
                        encode_udp_voice_legacy(0, voice_seq, &opus, terminator)
                    } else {
                        encode_udp_voice(0, voice_seq, &opus, terminator)
                    };
                    voice_seq = voice_seq.wrapping_add(sequence_span.max(1));
                    let outn = VOICE_OUT_COUNT.fetch_add(1, Ordering::Relaxed) + 1;
                    if outn <= 3 || outn % 100 == 0 {
                        eprintln!(
                            "[mumble] voice out bytes={} term={} udp={} n={}",
                            opus.len(),
                            terminator,
                            udp_ok,
                            outn
                        );
                    }
                    if udp_ok {
                        if let Some(state) = crypt.as_mut() {
                            if let Some(encrypted) = state.encrypt(&packet) {
                                let _ = udp.send(&encrypted);
                            }
                        }
                    } else {
                        // TCP is already TLS-protected. Mumble UDPTunnel
                        // carries the raw audio packet without OCB encryption.
                        write_msg(&mut stream, MSG_UDP_TUNNEL, &packet)?;
                    }
                }
            }
        }
    }
}

fn supports_protobuf_udp(version: &Version) -> bool {
    if version.version_v2 != 0 {
        version.version_v2 >= PROTOCOL_VERSION_V2
    } else {
        version.version_v1 >= PROTOCOL_VERSION_V1
    }
}

fn tls_server_name(host: &str) -> Result<ServerName<'static>, String> {
    ServerName::try_from(host.to_string())
        .map_err(|_| format!("invalid TLS host name: {host}"))
}

fn write_msg<S: Write>(stream: &mut S, typ: u16, payload: &[u8]) -> Result<(), String> {
    let frame = encode_tcp_frame(typ, payload);
    stream
        .write_all(&frame)
        .map_err(|e| format!("tls write: {e}"))?;
    stream.flush().ok();
    Ok(())
}

fn handle_voice_datagram(
    datagram: &[u8],
    tunneled: bool,
    crypt: &mut Option<CryptState>,
    events: &Sender<Event>,
) -> DatagramResult {
    let plain = if tunneled {
        datagram.to_vec()
    } else if let Some(state) = crypt.as_mut() {
        match state.decrypt(datagram) {
            Some(buf) => buf,
            None => return DatagramResult::DecryptFailed,
        }
    } else {
        return DatagramResult::Invalid;
    };

    match decode_udp(&plain, true) {
        mumbleut_proto::UdpPacket::Voice {
            session,
            sequence,
            opus,
            terminator,
            ..
        } => {
            let n = VOICE_IN_COUNT.fetch_add(1, Ordering::Relaxed) + 1;
            if n <= 3 || n % 100 == 0 {
                eprintln!(
                    "[mumble] voice in session={} seq={} bytes={} n={}",
                    session.unwrap_or(0),
                    sequence,
                    opus.len(),
                    n
                );
            }
            let _ = events.send(Event::Talking {
                session: session.unwrap_or(0),
                sequence,
                opus,
                terminator,
            });
            DatagramResult::Valid
        }
        mumbleut_proto::UdpPacket::Ping { .. } => DatagramResult::Valid,
        mumbleut_proto::UdpPacket::Unknown(raw) => {
            if !raw.is_empty() {
                eprintln!(
                    "[mumble] unknown voice datagram type=0x{:02x} len={}",
                    raw[0],
                    raw.len()
                );
            }
            DatagramResult::Invalid
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mumbleut_proto::{encode_udp_voice, MSG_VERSION};
    use std::sync::mpsc;
    use std::time::Duration;

    #[test]
    fn udp_format_uses_v2_when_present_and_v1_as_fallback() {
        let mut v = Version::client();
        assert!(supports_protobuf_udp(&v));

        v.version_v2 = 0;
        v.version_v1 = PROTOCOL_VERSION_V1 - 1;
        assert!(!supports_protobuf_udp(&v));

        v.version_v1 = 0;
        v.version_v2 = PROTOCOL_VERSION_V2;
        assert!(supports_protobuf_udp(&v));

        v.version_v1 = PROTOCOL_VERSION_V1;
        v.version_v2 = PROTOCOL_VERSION_V2 - (1u64 << 32);
        assert!(!supports_protobuf_udp(&v));
    }

    #[test]
    fn tcp_version_frame_is_six_byte_header() {
        let payload = Version::client().encode();
        let frame = encode_tcp_frame(MSG_VERSION, &payload);
        assert_eq!(&frame[..2], &MSG_VERSION.to_be_bytes());
        assert_eq!(
            u32::from_be_bytes(frame[2..6].try_into().unwrap()) as usize,
            payload.len()
        );
    }

    #[test]
    fn tls_server_name_accepts_ip_and_dns() {
        assert!(tls_server_name("39.98.74.240").is_ok());
        assert!(tls_server_name("voice.example.net").is_ok());
    }

    #[test]
    fn murmur_self_signed_emits_untrusted_not_blank_disconnect() {
        let Ok(host) = std::env::var("MUMBLEUT_LIVE_HOST") else {
            return;
        };
        let port = std::env::var("MUMBLEUT_LIVE_PORT")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(64738);
        let username = std::env::var("MUMBLEUT_LIVE_USERNAME")
            .unwrap_or_else(|_| "phablet".into());
        let (cmd_tx, cmd_rx) = mpsc::channel();
        let (ev_tx, ev_rx) = mpsc::channel();
        let opts = ConnectOptions {
            host,
            port,
            username,
            password: String::new(),
            tokens: Vec::new(),
            trusted_fingerprints: Vec::new(),
            client_cert_pem: None,
            client_key_pem: None,
        };
        let thread = std::thread::spawn(move || run(opts, cmd_rx, ev_tx));
        let event = ev_rx
            .recv_timeout(Duration::from_secs(15))
            .expect("protocol event");
        match event {
            Event::UntrustedCertificate {
                fingerprint_sha256, ..
            } => {
                assert_eq!(fingerprint_sha256.len(), 64);
            }
            other => panic!("expected untrusted cert, got {other:?}"),
        }
        drop(cmd_tx);
        let _ = thread.join();
    }

    #[test]
    fn murmur_trusted_fingerprint_gets_past_tls() {
        let Ok(host) = std::env::var("MUMBLEUT_LIVE_HOST") else {
            return;
        };
        let port = std::env::var("MUMBLEUT_LIVE_PORT")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(64738);
        let username = std::env::var("MUMBLEUT_LIVE_USERNAME")
            .unwrap_or_else(|_| "phablet".into());
        let (cmd_tx, cmd_rx) = mpsc::channel();
        let (ev_tx, ev_rx) = mpsc::channel();
        let opts = ConnectOptions {
            host: host.clone(),
            port,
            username: username.clone(),
            password: String::new(),
            tokens: Vec::new(),
            trusted_fingerprints: Vec::new(),
            client_cert_pem: None,
            client_key_pem: None,
        };
        let thread = std::thread::spawn(move || run(opts, cmd_rx, ev_tx));
        let Event::UntrustedCertificate {
            fingerprint_sha256,
            ..
        } = ev_rx
            .recv_timeout(Duration::from_secs(15))
            .expect("untrusted")
        else {
            panic!("first connect did not prompt for cert");
        };
        drop(cmd_tx);
        let _ = thread.join();

        let (cmd_tx, cmd_rx) = mpsc::channel();
        let (ev_tx, ev_rx) = mpsc::channel();
        let opts = ConnectOptions {
            host,
            port,
            username,
            password: String::new(),
            tokens: Vec::new(),
            trusted_fingerprints: vec![fingerprint_sha256],
            client_cert_pem: None,
            client_key_pem: None,
        };
        let thread = std::thread::spawn(move || run(opts, cmd_rx, ev_tx));
        let mut saw_progress = false;
        let deadline = std::time::Instant::now() + Duration::from_secs(20);
        while std::time::Instant::now() < deadline {
            match ev_rx.recv_timeout(Duration::from_secs(5)) {
                Ok(Event::UntrustedCertificate { .. }) => {
                    panic!("trusted fingerprint still treated as untrusted")
                }
                Ok(Event::Connected { session, .. }) => {
                    saw_progress = true;
                    assert!(session > 0);
                    break;
                }
                Ok(Event::Rejected { reason }) | Ok(Event::Disconnected { reason }) => {
                    saw_progress = true;
                    assert!(!reason.is_empty());
                    break;
                }
                Ok(_) => continue,
                Err(_) => break,
            }
        }
        let _ = cmd_tx.send(Command::Shutdown);
        let _ = thread.join();
        assert!(
            saw_progress,
            "trusted TLS handshake produced no session event"
        );
    }

    // Live two-client relay check. Enable with MUMBLEUT_LIVE_BOOKMARK pointing
    // at a bookmarks.json; credentials are parsed locally and never printed.
    #[test]
    fn live_two_clients_relay_voice() {
        let path = match std::env::var("MUMBLEUT_LIVE_BOOKMARK") {
            Ok(p) => p,
            Err(_) => return,
        };
        let raw = std::fs::read_to_string(&path).expect("read bookmark");
        let value: serde_json::Value = serde_json::from_str(&raw).expect("bookmark json");
        let bm = &value[0];
        let host = bm["host"].as_str().unwrap().to_string();
        let port = bm["port"].as_u64().unwrap() as u16;
        let user = bm["username"].as_str().unwrap().to_string();
        let password = bm["password"].as_str().unwrap().to_string();
        let fp = bm["fingerprint"].as_str().unwrap().to_string();
        let make = |suffix: &str| ConnectOptions {
            host: host.clone(),
            port,
            username: format!("{}{}", user, suffix),
            password: password.clone(),
            tokens: Vec::new(),
            trusted_fingerprints: vec![fp.clone()],
            client_cert_pem: None,
            client_key_pem: None,
        };
        let a_opts = make("-A");
        let b_opts = make("-B");
        let (a_cmd, a_rx) = mpsc::channel();
        let (a_ev_tx, a_ev_rx) = mpsc::channel();
        let a_thread = std::thread::spawn(move || run(a_opts, a_rx, a_ev_tx));
        let (b_cmd, b_rx) = mpsc::channel();
        let (b_ev_tx, b_ev_rx) = mpsc::channel();
        let b_thread = std::thread::spawn(move || run(b_opts, b_rx, b_ev_tx));

        fn wait_connected(rx: &Receiver<Event>) -> u32 {
            let deadline = std::time::Instant::now() + Duration::from_secs(20);
            while std::time::Instant::now() < deadline {
                match rx.recv_timeout(Duration::from_secs(3)) {
                    Ok(Event::Connected { session, .. }) => return session,
                    Ok(Event::Rejected { reason }) | Ok(Event::Disconnected { reason }) => {
                        panic!("connect failed: {reason}")
                    }
                    Ok(_) => {}
                    Err(_) => {}
                }
            }
            panic!("no ServerSync");
        }
        let _a_session = wait_connected(&a_ev_rx);
        let _b_session = wait_connected(&b_ev_rx);
        std::thread::sleep(Duration::from_millis(400));

        let payload = vec![0x11u8, 0x22, 0x33, 0x44, 0x55, 0x66, 0x77];
        for i in 0..3u64 {
            let _ = b_cmd.send(Command::Voice {
                opus: payload.clone(),
                terminator: i == 2,
                sequence_span: 2,
            });
            std::thread::sleep(Duration::from_millis(60));
        }

        let deadline = std::time::Instant::now() + Duration::from_secs(8);
        let mut got = false;
        while std::time::Instant::now() < deadline && !got {
            match a_ev_rx.recv_timeout(Duration::from_secs(2)) {
                Ok(Event::Talking { opus, .. }) => {
                    if opus == payload {
                        got = true;
                    }
                }
                Ok(_) => {}
                Err(_) => {}
            }
        }
        let _ = a_cmd.send(Command::Shutdown);
        let _ = b_cmd.send(Command::Shutdown);
        let _ = a_thread.join();
        let _ = b_thread.join();
        assert!(got, "client A did not receive relayed voice from client B");
    }

    // Sends a continuous 440 Hz tone through the real server for ~9 s so an
    // external monitor recording can measure playback continuity.
    #[test]
    fn live_send_tone_for_continuity() {
        let path = match std::env::var("MUMBLEUT_LIVE_BOOKMARK") {
            Ok(p) => p,
            Err(_) => return,
        };
        let raw = std::fs::read_to_string(&path).expect("read bookmark");
        let value: serde_json::Value = serde_json::from_str(&raw).expect("json");
        let bm = &value[0];
        let opts = ConnectOptions {
            host: bm["host"].as_str().unwrap().to_string(),
            port: bm["port"].as_u64().unwrap() as u16,
            username: format!("{}-Tone", bm["username"].as_str().unwrap()),
            password: bm["password"].as_str().unwrap().to_string(),
            tokens: Vec::new(),
            trusted_fingerprints: vec![bm["fingerprint"].as_str().unwrap().to_string()],
            client_cert_pem: None,
            client_key_pem: None,
        };
        let (cmd, cmd_rx) = mpsc::channel();
        let (ev_tx, ev_rx) = mpsc::channel();
        let th = std::thread::spawn(move || run(opts, cmd_rx, ev_tx));
        let deadline = std::time::Instant::now() + Duration::from_secs(20);
        let mut connected = false;
        while std::time::Instant::now() < deadline && !connected {
            if let Ok(Event::Connected { .. }) = ev_rx.recv_timeout(Duration::from_secs(3)) {
                connected = true;
            }
        }
        assert!(connected, "sender did not connect");
        let mut phase = 0.0f64;
        let start = std::time::Instant::now();
        let mut sent = 0u64;
        // Absolute 20 ms pacing so the stream is a true 50 fps source.
        while start.elapsed() < Duration::from_secs(9) {
            let target = start + Duration::from_micros(20_000 * sent);
            let now = std::time::Instant::now();
            if target > now {
                std::thread::sleep(target - now);
            }
            let mut pcm = vec![0i16; 960];
            for s in pcm.iter_mut() {
                *s = (7000.0 * (phase).sin()) as i16;
                phase += 2.0 * std::f64::consts::PI * 440.0 / 48000.0;
            }
            let opus = mumbleut_audio::encode_opus_20ms(&pcm);
            if !opus.is_empty() {
                let _ = cmd.send(Command::Voice {
                    opus,
                    terminator: false,
                    sequence_span: 2,
                });
            }
            sent += 1;
        }
        let _ = cmd.send(Command::Voice {
            opus: Vec::new(),
            terminator: true,
            sequence_span: 1,
        });
        let _ = cmd.send(Command::Shutdown);
        let _ = th.join();
    }

    #[test]
    fn tunneled_voice_is_raw_and_preserves_sequence() {
        let packet = encode_udp_voice(0, 42, &[1, 2, 3], false);
        let (tx, rx) = mpsc::channel();
        let mut crypt = None;
        assert_eq!(
            handle_voice_datagram(&packet, true, &mut crypt, &tx),
            DatagramResult::Valid
        );
        match rx.recv_timeout(Duration::from_millis(100)).unwrap() {
            Event::Talking {
                sequence,
                opus,
                terminator,
                ..
            } => {
                assert_eq!(sequence, 42);
                assert_eq!(opus, vec![1, 2, 3]);
                assert!(!terminator);
            }
            other => panic!("unexpected event: {other:?}"),
        }
    }

    #[test]
    fn voice_command_packet_is_legacy_opus() {
        let pkt = encode_udp_voice(0, 1, &[9, 9, 9], true);
        match decode_udp(&pkt, true) {
            mumbleut_proto::UdpPacket::Voice { terminator, opus, .. } => {
                assert!(terminator);
                assert_eq!(opus, vec![9, 9, 9]);
            }
            other => panic!("{other:?}"),
        }
    }
}
