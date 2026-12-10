//! herdr-core's framed mode: `[channel u32 LE][kind u8][len u32 LE][payload]`.

use std::io::{self, Read};

pub const DATA: u8 = 0;
pub const CREDIT: u8 = 1;
pub const CLOSE: u8 = 2;
pub const RESIZE: u8 = 3;

/// The protocol's limit on one payload.
pub const MAX_PAYLOAD: usize = 16 << 20;

pub fn encode(channel: u32, kind: u8, payload: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(9 + payload.len());
    out.extend_from_slice(&channel.to_le_bytes());
    out.push(kind);
    out.extend_from_slice(&(payload.len() as u32).to_le_bytes());
    out.extend_from_slice(payload);
    out
}

pub fn read(r: &mut impl Read) -> io::Result<(u32, u8, Vec<u8>)> {
    let mut head = [0u8; 9];
    r.read_exact(&mut head)?;
    let channel = u32::from_le_bytes([head[0], head[1], head[2], head[3]]);
    let len = u32::from_le_bytes([head[5], head[6], head[7], head[8]]) as usize;
    if len > MAX_PAYLOAD {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "frame too big"));
    }
    let mut payload = vec![0; len];
    r.read_exact(&mut payload)?;
    Ok((channel, head[4], payload))
}

pub fn resize_payload(cols: u16, rows: u16) -> [u8; 4] {
    let [a, b] = cols.to_le_bytes();
    let [c, d] = rows.to_le_bytes();
    [a, b, c, d]
}

/// Splits a byte stream into lines; frame boundaries can fall anywhere.
#[derive(Default)]
pub struct Lines {
    partial: Vec<u8>,
}

impl Lines {
    const MAX_LINE: usize = 16 << 20;

    pub fn push(&mut self, bytes: &[u8]) -> Vec<Vec<u8>> {
        let mut lines = Vec::new();
        for piece in bytes.split_inclusive(|b| *b == b'\n') {
            self.partial.extend_from_slice(piece);
            if self.partial.ends_with(b"\n") {
                self.partial.pop();
                let line = std::mem::take(&mut self.partial);
                if !line.iter().all(u8::is_ascii_whitespace) {
                    lines.push(line);
                }
            } else if self.partial.len() > Self::MAX_LINE {
                self.partial.clear();
            }
        }
        lines
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_round_trip() {
        let bytes = encode(7, DATA, b"hello");
        assert_eq!(&bytes[..9], &[7, 0, 0, 0, 0, 5, 0, 0, 0]);
        let (ch, kind, payload) = read(&mut &bytes[..]).unwrap();
        assert_eq!((ch, kind, payload.as_slice()), (7, DATA, &b"hello"[..]));
    }

    #[test]
    fn short_input_is_an_error() {
        let bytes = encode(1, DATA, b"hello");
        assert!(read(&mut &bytes[..12]).is_err());
    }

    #[test]
    fn huge_length_is_refused() {
        let mut bytes = encode(1, DATA, b"");
        bytes[5..9].copy_from_slice(&(MAX_PAYLOAD as u32 + 1).to_le_bytes());
        assert!(read(&mut &bytes[..]).is_err());
    }

    #[test]
    fn resize_is_two_u16() {
        assert_eq!(resize_payload(100, 40), [100, 0, 40, 0]);
    }

    #[test]
    fn lines_split_anywhere() {
        let mut l = Lines::default();
        assert!(l.push(b"{\"a\"").is_empty());
        assert_eq!(l.push(b":1}\n\n{\"b\":2}\n{\"c\""), vec![b"{\"a\":1}".to_vec(), b"{\"b\":2}".to_vec()]);
        assert_eq!(l.push(b":3}\n"), vec![b"{\"c\":3}".to_vec()]);
    }
}
