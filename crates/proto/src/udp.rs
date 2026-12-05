//! Legacy UDP voice/ping packets used by Mumble 1.3–1.5 mixed rooms.
//!
//! Header byte: `type << 5 | target`. Opus frames follow a varint length whose
//! high bit `0x2000` marks the end of a transmission.

use crate::pb::{
    decode_fields, decode_varint, encode_bool, encode_bytes, encode_varint, encode_varint_field,
};

pub const UDP_TYPE_PING: u8 = 1;
pub const UDP_TYPE_OPUS: u8 = 4;
pub const UDP_PROTO_AUDIO: u8 = 0;
pub const UDP_PROTO_PING: u8 = 1;
const OPUS_TERMINATOR: u64 = 0x2000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UdpPacket {
    Ping {
        timestamp: u64,
    },
    Voice {
        target: u8,
        session: Option<u32>,
        sequence: u64,
        opus: Vec<u8>,
        terminator: bool,
    },
    Unknown(Vec<u8>),
}

pub fn encode_udp_ping(timestamp: u64) -> Vec<u8> {
    encode_udp_ping_proto(timestamp)
}

/// Mumble 1.5 protobuf UDP ping: type byte 1 + `Ping{ timestamp = 1 }`.
pub fn encode_udp_ping_proto(timestamp: u64) -> Vec<u8> {
    let mut out = vec![UDP_PROTO_PING];
    encode_varint_field(1, timestamp, &mut out);
    out
}

pub fn encode_udp_ping_legacy(timestamp: u64) -> Vec<u8> {
    let mut out = vec![UDP_TYPE_PING << 5];
    encode_varint(timestamp, &mut out);
    out
}

pub fn encode_udp_voice(target: u8, sequence: u64, opus: &[u8], terminator: bool) -> Vec<u8> {
    encode_udp_voice_proto(target, sequence, opus, terminator)
}

/// Mumble 1.5 protobuf UDP audio (`MumbleUDP.proto`).
pub fn encode_udp_voice_proto(target: u8, sequence: u64, opus: &[u8], terminator: bool) -> Vec<u8> {
    let mut payload = Vec::new();
    encode_varint_field(1, target as u64, &mut payload);
    encode_varint_field(4, sequence, &mut payload);
    encode_bytes(5, opus, &mut payload);
    if terminator {
        encode_bool(16, true, &mut payload);
    }
    let mut out = vec![UDP_PROTO_AUDIO];
    out.extend_from_slice(&payload);
    out
}

/// Legacy 1.3/1.4 UDP Opus packet, kept for mixed rooms and tests.
pub fn encode_udp_voice_legacy(target: u8, sequence: u64, opus: &[u8], terminator: bool) -> Vec<u8> {
    let mut out = vec![(UDP_TYPE_OPUS << 5) | (target & 0x1f)];
    encode_varint(sequence, &mut out);
    let mut header = opus.len() as u64;
    if terminator {
        header |= OPUS_TERMINATOR;
    }
    encode_varint(header, &mut out);
    out.extend_from_slice(opus);
    out
}

pub fn decode_udp(buf: &[u8], incoming: bool) -> UdpPacket {
    if buf.is_empty() {
        return UdpPacket::Unknown(buf.to_vec());
    }
    let header = buf[0];
    // 1.5 protobuf: type byte 0 = Audio, 1 = Ping. Legacy uses type<<5 so
    // Opus is 0x80–0x9F and ping is 0x20.
    if header == UDP_PROTO_AUDIO {
        return decode_proto_audio(&buf[1..]);
    }
    if header == UDP_PROTO_PING {
        let timestamp = decode_fields(&buf[1..])
            .into_iter()
            .find(|f| f.number == 1)
            .map(|f| f.varint())
            .unwrap_or(0);
        return UdpPacket::Ping { timestamp };
    }
    let typ = header >> 5;
    let target = header & 0x1f;
    let rest = &buf[1..];
    match typ {
        UDP_TYPE_PING => {
            let timestamp = decode_varint(rest).map(|(v, _)| v).unwrap_or(0);
            UdpPacket::Ping { timestamp }
        }
        UDP_TYPE_OPUS => decode_opus(rest, target, incoming),
        _ => UdpPacket::Unknown(buf.to_vec()),
    }
}

fn decode_proto_audio(buf: &[u8]) -> UdpPacket {
    let mut session = None;
    let mut sequence = 0u64;
    let mut opus = Vec::new();
    let mut terminator = false;
    let mut target = 0u8;
    for field in decode_fields(buf) {
        match field.number {
            1 | 2 => target = field.varint() as u8,
            3 => session = Some(field.varint() as u32),
            4 => sequence = field.varint(),
            5 => opus = field.bytes(),
            16 => terminator = field.varint() != 0,
            _ => {}
        }
    }
    UdpPacket::Voice {
        target,
        session,
        sequence,
        opus,
        terminator,
    }
}

fn decode_opus(mut rest: &[u8], target: u8, incoming: bool) -> UdpPacket {
    let session = if incoming {
        let Some((session, n)) = decode_varint(rest) else {
            return UdpPacket::Unknown(rest.to_vec());
        };
        rest = &rest[n..];
        Some(session as u32)
    } else {
        None
    };
    let Some((sequence, n)) = decode_varint(rest) else {
        return UdpPacket::Unknown(rest.to_vec());
    };
    rest = &rest[n..];
    let Some((header, n)) = decode_varint(rest) else {
        return UdpPacket::Unknown(rest.to_vec());
    };
    rest = &rest[n..];
    let terminator = header & OPUS_TERMINATOR != 0;
    let len = (header & !OPUS_TERMINATOR) as usize;
    if rest.len() < len {
        return UdpPacket::Unknown(rest.to_vec());
    }
    UdpPacket::Voice {
        target,
        session,
        sequence,
        opus: rest[..len].to_vec(),
        terminator,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ping_roundtrip_legacy() {
        let bytes = encode_udp_ping_legacy(0x0102_0304_0506);
        match decode_udp(&bytes, false) {
            UdpPacket::Ping { timestamp } => assert_eq!(timestamp, 0x0102_0304_0506),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn ping_roundtrip_proto() {
        let bytes = encode_udp_ping(0x0a0b0c0d);
        assert_eq!(bytes[0], 1);
        match decode_udp(&bytes, false) {
            UdpPacket::Ping { timestamp } => assert_eq!(timestamp, 0x0a0b0c0d),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn opus_outgoing_has_no_session() {
        let bytes = encode_udp_voice_legacy(0, 12, b"opus-frame", true);
        match decode_udp(&bytes, false) {
            UdpPacket::Voice {
                session,
                sequence,
                opus,
                terminator,
                ..
            } => {
                assert_eq!(session, None);
                assert_eq!(sequence, 12);
                assert_eq!(opus, b"opus-frame");
                assert!(terminator);
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn proto_audio_roundtrip() {
        let bytes = encode_udp_voice_proto(0, 9, b"opus-frame", true);
        assert_eq!(bytes[0], 0);
        match decode_udp(&bytes, true) {
            UdpPacket::Voice {
                sequence,
                opus,
                terminator,
                ..
            } => {
                assert_eq!(sequence, 9);
                assert_eq!(opus, b"opus-frame");
                assert!(terminator);
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn proto_incoming_reads_sender_session() {
        let mut payload = Vec::new();
        encode_varint_field(2, 0, &mut payload);
        encode_varint_field(3, 13, &mut payload);
        encode_varint_field(4, 4, &mut payload);
        encode_bytes(5, b"abcd", &mut payload);
        let mut bytes = vec![0u8];
        bytes.extend_from_slice(&payload);
        match decode_udp(&bytes, true) {
            UdpPacket::Voice {
                session,
                sequence,
                opus,
                ..
            } => {
                assert_eq!(session, Some(13));
                assert_eq!(sequence, 4);
                assert_eq!(opus, b"abcd");
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn opus_incoming_reads_session_varint() {
        let mut bytes = vec![(UDP_TYPE_OPUS << 5)];
        encode_varint(77, &mut bytes);
        encode_varint(3, &mut bytes);
        encode_varint(4, &mut bytes);
        bytes.extend_from_slice(b"abcd");
        match decode_udp(&bytes, true) {
            UdpPacket::Voice {
                session,
                sequence,
                opus,
                terminator,
                ..
            } => {
                assert_eq!(session, Some(77));
                assert_eq!(sequence, 3);
                assert_eq!(opus, b"abcd");
                assert!(!terminator);
            }
            other => panic!("{other:?}"),
        }
    }
}
