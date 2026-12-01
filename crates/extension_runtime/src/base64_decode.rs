//! Pure RFC 4648 standard Base64 decoder for sidecar streaming body chunks.

/// Decodes standard Base64 (with `=` padding) into raw bytes.
pub(crate) fn decode_base64(input: &str) -> Result<Vec<u8>, &'static str> {
    let bytes = input.as_bytes();
    if bytes.is_empty() {
        return Ok(Vec::new());
    }
    if !bytes.len().is_multiple_of(4) {
        return Err("base64 length is not a multiple of 4");
    }
    let mut out = Vec::with_capacity((bytes.len() / 4) * 3);
    let (chunks, _) = bytes.as_chunks::<4>();
    let last_group = chunks.len() - 1;
    for (index, group) in chunks.iter().enumerate() {
        decode_group(*group, index == last_group, &mut out)?;
    }
    Ok(out)
}

fn decode_group(group: [u8; 4], is_last: bool, out: &mut Vec<u8>) -> Result<(), &'static str> {
    let [a, b, c, d] = group;
    let va = decode_char(a)?;
    let vb = decode_char(b)?;
    out.push((va << 2) | (vb >> 4));
    match (c, d) {
        (b'=', b'=') if is_last => Ok(()),
        (b'=', _) => Err("invalid base64 padding"),
        (_, b'=') if is_last => {
            let vc = decode_char(c)?;
            out.push((vb << 4) | (vc >> 2));
            Ok(())
        }
        (_, b'=') => Err("padding before end of base64 input"),
        _ => {
            let vc = decode_char(c)?;
            let vd = decode_char(d)?;
            out.push((vb << 4) | (vc >> 2));
            out.push((vc << 6) | vd);
            Ok(())
        }
    }
}

fn decode_char(byte: u8) -> Result<u8, &'static str> {
    match byte {
        b'A'..=b'Z' => Ok(byte - b'A'),
        b'a'..=b'z' => Ok(byte - b'a' + 26),
        b'0'..=b'9' => Ok(byte - b'0' + 52),
        b'+' => Ok(62),
        b'/' => Ok(63),
        _ => Err("invalid base64 character"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decode_base64_handles_empty_padding_and_binary() {
        assert_eq!(decode_base64("").expect("empty"), b"");
        assert_eq!(decode_base64("Zg==").expect("two pad"), b"f");
        assert_eq!(decode_base64("Zm8=").expect("one pad"), b"fo");
        assert_eq!(decode_base64("Zm9v").expect("no pad"), b"foo");
        assert_eq!(decode_base64("I0VYVE0zVQo=").expect("hls"), b"#EXTM3U\n");
        assert_eq!(
            decode_base64("/+8A").expect("high bytes"),
            [0xff, 0xef, 0x00]
        );
    }

    #[test]
    fn decode_base64_rejects_malformed_inputs() {
        assert!(decode_base64("abc").is_err());
        assert!(decode_base64("ab=c").is_err());
        assert!(decode_base64("Zg==Zm9v").is_err());
        assert!(decode_base64("Zm9!").is_err());
    }
}
