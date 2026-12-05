pub const TCP_HEADER_LEN: usize = 6;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TcpMessage {
    pub typ: u16,
    pub payload: Vec<u8>,
}

impl TcpMessage {
    pub fn new(typ: u16, payload: Vec<u8>) -> Self {
        Self { typ, payload }
    }
}

pub fn encode_tcp_frame(typ: u16, payload: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(TCP_HEADER_LEN + payload.len());
    out.extend_from_slice(&typ.to_be_bytes());
    out.extend_from_slice(&(payload.len() as u32).to_be_bytes());
    out.extend_from_slice(payload);
    out
}

/// Returns the first complete frame and the unconsumed tail. `None` when more
/// bytes are required. Oversize frames (>8 MiB) are treated as corrupt.
pub fn decode_tcp_frame(buf: &[u8]) -> Option<(TcpMessage, &[u8])> {
    if buf.len() < TCP_HEADER_LEN {
        return None;
    }
    let typ = u16::from_be_bytes([buf[0], buf[1]]);
    let len = u32::from_be_bytes([buf[2], buf[3], buf[4], buf[5]]) as usize;
    if len > 8 * 1024 * 1024 {
        return Some((
            TcpMessage {
                typ: u16::MAX,
                payload: Vec::new(),
            },
            &[],
        ));
    }
    if buf.len() < TCP_HEADER_LEN + len {
        return None;
    }
    let payload = buf[TCP_HEADER_LEN..TCP_HEADER_LEN + len].to_vec();
    Some((TcpMessage { typ, payload }, &buf[TCP_HEADER_LEN + len..]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn incomplete_frame_waits() {
        assert!(decode_tcp_frame(&[0, 2, 0, 0, 0, 4, 1, 2]).is_none());
    }

    #[test]
    fn two_frames_split() {
        let mut buf = encode_tcp_frame(2, b"ab");
        buf.extend_from_slice(&encode_tcp_frame(3, b"xyz"));
        let (first, rest) = decode_tcp_frame(&buf).unwrap();
        assert_eq!(first.typ, 2);
        assert_eq!(first.payload, b"ab");
        let (second, rest) = decode_tcp_frame(rest).unwrap();
        assert_eq!(second.typ, 3);
        assert_eq!(second.payload, b"xyz");
        assert!(rest.is_empty());
    }
}
