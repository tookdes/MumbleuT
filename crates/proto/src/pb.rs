//! Minimal protobuf2 wire codec. Unknown fields are skipped so a 1.5 server
//! can send newer optional tags without breaking the client.

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Field<'a> {
    pub number: u32,
    pub wire: u8,
    pub data: &'a [u8],
    pub var: u64,
}

impl<'a> Field<'a> {
    pub fn varint(&self) -> u64 {
        self.var
    }

    pub fn bytes(&self) -> Vec<u8> {
        self.data.to_vec()
    }

    pub fn string(&self) -> String {
        String::from_utf8_lossy(self.data).into_owned()
    }
}

pub fn encode_varint(mut value: u64, out: &mut Vec<u8>) {
    loop {
        let mut byte = (value & 0x7f) as u8;
        value >>= 7;
        if value != 0 {
            byte |= 0x80;
        }
        out.push(byte);
        if value == 0 {
            break;
        }
    }
}

pub fn decode_varint(buf: &[u8]) -> Option<(u64, usize)> {
    let mut value = 0u64;
    let mut shift = 0;
    for (i, byte) in buf.iter().copied().enumerate() {
        if i > 9 {
            return None;
        }
        value |= u64::from(byte & 0x7f) << shift;
        if byte & 0x80 == 0 {
            return Some((value, i + 1));
        }
        shift += 7;
    }
    None
}

pub fn encode_varint_field(number: u32, value: u64, out: &mut Vec<u8>) {
    encode_varint(u64::from(number) << 3, out);
    encode_varint(value, out);
}

pub fn encode_bytes(number: u32, value: &[u8], out: &mut Vec<u8>) {
    encode_varint((u64::from(number) << 3) | 2, out);
    encode_varint(value.len() as u64, out);
    out.extend_from_slice(value);
}

pub fn encode_string(number: u32, value: &str, out: &mut Vec<u8>) {
    encode_bytes(number, value.as_bytes(), out);
}

pub fn encode_bool(number: u32, value: bool, out: &mut Vec<u8>) {
    encode_varint_field(number, u64::from(value), out);
}

pub fn decode_fields(buf: &[u8]) -> Vec<Field<'_>> {
    let mut fields = Vec::new();
    let mut rest = buf;
    while !rest.is_empty() {
        let Some((key, n)) = decode_varint(rest) else {
            break;
        };
        rest = &rest[n..];
        let number = (key >> 3) as u32;
        let wire = (key & 7) as u8;
        match wire {
            0 => {
                let Some((var, n)) = decode_varint(rest) else {
                    break;
                };
                rest = &rest[n..];
                fields.push(Field {
                    number,
                    wire,
                    data: &[],
                    var,
                });
            }
            1 => {
                if rest.len() < 8 {
                    break;
                }
                fields.push(Field {
                    number,
                    wire,
                    data: &rest[..8],
                    var: 0,
                });
                rest = &rest[8..];
            }
            2 => {
                let Some((len, n)) = decode_varint(rest) else {
                    break;
                };
                rest = &rest[n..];
                let len = len as usize;
                if rest.len() < len {
                    break;
                }
                fields.push(Field {
                    number,
                    wire,
                    data: &rest[..len],
                    var: 0,
                });
                rest = &rest[len..];
            }
            5 => {
                if rest.len() < 4 {
                    break;
                }
                fields.push(Field {
                    number,
                    wire,
                    data: &rest[..4],
                    var: 0,
                });
                rest = &rest[4..];
            }
            _ => break,
        }
    }
    fields
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn varint_edges() {
        let mut buf = Vec::new();
        encode_varint(0, &mut buf);
        encode_varint(127, &mut buf);
        encode_varint(128, &mut buf);
        encode_varint(300, &mut buf);
        let (a, n) = decode_varint(&buf).unwrap();
        assert_eq!(a, 0);
        let (b, m) = decode_varint(&buf[n..]).unwrap();
        assert_eq!(b, 127);
        let (c, k) = decode_varint(&buf[n + m..]).unwrap();
        assert_eq!(c, 128);
        let (d, _) = decode_varint(&buf[n + m + k..]).unwrap();
        assert_eq!(d, 300);
    }

    #[test]
    fn skips_unknown_length_delimited_field() {
        let mut buf = Vec::new();
        encode_string(9, "skip-me", &mut buf);
        encode_varint_field(1, 42, &mut buf);
        let fields = decode_fields(&buf);
        assert_eq!(fields.len(), 2);
        assert_eq!(fields[0].number, 9);
        assert_eq!(fields[1].varint(), 42);
    }
}
