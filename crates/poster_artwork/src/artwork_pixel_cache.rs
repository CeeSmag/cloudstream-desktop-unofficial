//! Pure versioned binary codec for pre-decoded persistent artwork thumbnails (`.px`).
//!
//! Layout (16-byte little-endian header followed by raw pixels):
//! - bytes 0..4:   magic `b"CSPX"`
//! - bytes 4..6:   format version (`1u16`)
//! - byte  6:      pixel format (`0` = `Rgb8`, `1` = `Rgba8`)
//! - byte  7:      reserved (`0`)
//! - bytes 8..12:  width (`u32`)
//! - bytes 12..16: height (`u32`)
//! - bytes 16..:   `width * height * format.bytes_per_pixel()` raw pixel bytes

use crate::{DecodedArtwork, PixelFormat};

const MAGIC: [u8; 4] = *b"CSPX";
const VERSION: u16 = 1;
const FORMAT_RGB8: u8 = 0;
const FORMAT_RGBA8: u8 = 1;
const HEADER_LEN: usize = 16;

/// Upper bound on a single cached `.px` file (8 MiB; well above a 1280x720 RGBA8 Hero backdrop).
pub(crate) const MAX_PIXEL_CACHE_BYTES: usize = 8 * 1024 * 1024;

/// Encodes `artwork` into a validated `.px` byte buffer, or `None` if dimensions or length exceed
/// bounds.
pub(crate) fn encode_cached_pixels(artwork: &DecodedArtwork) -> Option<Vec<u8>> {
    let expected = expected_pixel_bytes(artwork.width, artwork.height, artwork.format)?;
    if artwork.pixels.len() != expected {
        return None;
    }
    let total = HEADER_LEN.checked_add(expected)?;
    if total > MAX_PIXEL_CACHE_BYTES {
        return None;
    }
    let format_byte = match artwork.format {
        PixelFormat::Rgb8 => FORMAT_RGB8,
        PixelFormat::Rgba8 => FORMAT_RGBA8,
    };
    let mut out = Vec::with_capacity(total);
    out.extend_from_slice(&MAGIC);
    out.extend_from_slice(&VERSION.to_le_bytes());
    out.push(format_byte);
    out.push(0);
    out.extend_from_slice(&artwork.width.to_le_bytes());
    out.extend_from_slice(&artwork.height.to_le_bytes());
    out.extend_from_slice(&artwork.pixels);
    Some(out)
}

/// Decodes and validates a `.px` byte buffer against `(max_width, max_height)`.
/// Returns `None` on any magic/version mismatch, truncation, corruption, or oversize dimensions.
pub(crate) fn decode_cached_pixels(
    bytes: &[u8],
    max_width: u32,
    max_height: u32,
) -> Option<DecodedArtwork> {
    if bytes.len() < HEADER_LEN || bytes.len() > MAX_PIXEL_CACHE_BYTES {
        return None;
    }
    if bytes.get(0..4)? != MAGIC {
        return None;
    }
    let version = u16::from_le_bytes(bytes.get(4..6)?.try_into().ok()?);
    if version != VERSION || *bytes.get(7)? != 0 {
        return None;
    }
    let format = match *bytes.get(6)? {
        FORMAT_RGB8 => PixelFormat::Rgb8,
        FORMAT_RGBA8 => PixelFormat::Rgba8,
        _ => return None,
    };
    let width = u32::from_le_bytes(bytes.get(8..12)?.try_into().ok()?);
    let height = u32::from_le_bytes(bytes.get(12..16)?.try_into().ok()?);
    if width == 0 || height == 0 || width > max_width || height > max_height {
        return None;
    }
    let expected = expected_pixel_bytes(width, height, format)?;
    let payload = bytes.get(HEADER_LEN..)?;
    if payload.len() != expected {
        return None;
    }
    Some(DecodedArtwork {
        width,
        height,
        format,
        pixels: payload.to_vec(),
    })
}

fn expected_pixel_bytes(width: u32, height: u32, format: PixelFormat) -> Option<usize> {
    if width == 0 || height == 0 {
        return None;
    }
    let w = usize::try_from(width).ok()?;
    let h = usize::try_from(height).ok()?;
    w.checked_mul(h)?.checked_mul(format.bytes_per_pixel())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(format: PixelFormat, width: u32, height: u32) -> DecodedArtwork {
        let len = (width as usize) * (height as usize) * format.bytes_per_pixel();
        let pixels = (0..len).map(|i| (i % 251) as u8).collect();
        DecodedArtwork {
            width,
            height,
            format,
            pixels,
        }
    }

    #[test]
    fn encode_then_decode_round_trips_rgb8_and_rgba8() {
        for format in [PixelFormat::Rgb8, PixelFormat::Rgba8] {
            let original = sample(format, 24, 36);
            let encoded = encode_cached_pixels(&original).expect("encode");
            let decoded = decode_cached_pixels(&encoded, 240, 360).expect("decode");
            assert_eq!(decoded, original);
        }
    }

    #[test]
    fn decode_rejects_bad_magic_version_format_truncation_and_oversize() {
        let valid = encode_cached_pixels(&sample(PixelFormat::Rgb8, 8, 6)).expect("encode");

        let mut bad_magic = valid.clone();
        bad_magic[0] = b'X';
        assert_eq!(decode_cached_pixels(&bad_magic, 64, 64), None);

        let mut bad_version = valid.clone();
        bad_version[4] = 9;
        assert_eq!(decode_cached_pixels(&bad_version, 64, 64), None);

        let mut bad_format = valid.clone();
        bad_format[6] = 2;
        assert_eq!(decode_cached_pixels(&bad_format, 64, 64), None);

        let mut bad_reserved = valid.clone();
        bad_reserved[7] = 1;
        assert_eq!(decode_cached_pixels(&bad_reserved, 64, 64), None);

        assert_eq!(
            decode_cached_pixels(&valid[..valid.len() - 1], 64, 64),
            None
        );
        assert_eq!(decode_cached_pixels(&valid, 4, 64), None);
        assert_eq!(decode_cached_pixels(&valid, 64, 4), None);
        assert_eq!(decode_cached_pixels(&valid[..10], 64, 64), None);
    }

    #[test]
    fn encode_rejects_mismatched_buffer_or_zero_dimension() {
        let mut wrong_len = sample(PixelFormat::Rgb8, 4, 4);
        wrong_len.pixels.pop();
        assert_eq!(encode_cached_pixels(&wrong_len), None);

        let zero_dim = DecodedArtwork {
            width: 0,
            height: 4,
            format: PixelFormat::Rgb8,
            pixels: Vec::new(),
        };
        assert_eq!(encode_cached_pixels(&zero_dim), None);
    }
}
