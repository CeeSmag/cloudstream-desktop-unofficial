//! Minimal RFC 4648 base64 codec for `WebViewResolver` scripts and script results.
//!
//! Keeps `cloudflare_window` free of an extra crate dependency while handling arbitrary UTF-8
//! scripts and JSON script outputs safely.

const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// Encodes `input` as standard padded RFC 4648 base64.
pub fn encode(input: &[u8]) -> String {
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = u32::from(chunk.first().copied().unwrap_or(0));
        let b1 = u32::from(chunk.get(1).copied().unwrap_or(0));
        let b2 = u32::from(chunk.get(2).copied().unwrap_or(0));
        let n = (b0 << 16) | (b1 << 8) | b2;
        push_char(&mut out, ((n >> 18) & 0x3f) as usize);
        push_char(&mut out, ((n >> 12) & 0x3f) as usize);
        if chunk.len() > 1 {
            push_char(&mut out, ((n >> 6) & 0x3f) as usize);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            push_char(&mut out, (n & 0x3f) as usize);
        } else {
            out.push('=');
        }
    }
    out
}

fn push_char(out: &mut String, idx: usize) {
    if let Some(&byte) = TABLE.get(idx) {
        out.push(byte as char);
    }
}

/// Decodes standard padded or unpadded RFC 4648 base64 into raw bytes; `None` on invalid input.
pub fn decode(input: &str) -> Option<Vec<u8>> {
    let clean: Vec<u8> = input.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    if clean.is_empty() {
        return Some(Vec::new());
    }
    let mut out = Vec::with_capacity((clean.len() * 3) / 4);
    let mut buf: u32 = 0;
    let mut bits: u8 = 0;
    for byte in clean {
        if byte == b'=' {
            break;
        }
        let val = decode_sextet(byte)?;
        buf = (buf << 6) | u32::from(val);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(((buf >> bits) & 0xff) as u8);
        }
    }
    Some(out)
}

/// Decodes base64 as UTF-8 text; `None` if base64 or UTF-8 is invalid.
pub fn decode_utf8(input: &str) -> Option<String> {
    String::from_utf8(decode(input)?).ok()
}

fn decode_sextet(byte: u8) -> Option<u8> {
    match byte {
        b'A'..=b'Z' => Some(byte - b'A'),
        b'a'..=b'z' => Some(byte - b'a' + 26),
        b'0'..=b'9' => Some(byte - b'0' + 52),
        b'+' => Some(62),
        b'/' => Some(63),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_empty_ascii_and_utf8() {
        for sample in ["", "a", "ab", "abc", "document.title", "héllo 🎬\nline2"] {
            let encoded = encode(sample.as_bytes());
            assert_eq!(decode_utf8(&encoded).as_deref(), Some(sample));
        }
    }

    #[test]
    fn rejects_invalid_base64_and_invalid_utf8() {
        assert_eq!(decode("not!valid"), None);
        assert_eq!(decode_utf8(&encode(&[0xff, 0xfe])), None);
    }
}
