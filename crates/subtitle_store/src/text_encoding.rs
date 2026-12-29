//! Reads the text of a subtitle in the encoding it was written in.

use crate::arabic_code_pages::arabic_text;

/// The Windows-1252 characters for the bytes 0x80 to 0x9F (the rest equals Latin-1).
const WINDOWS_1252: [char; 32] = [
    '\u{20AC}', '\u{81}', '\u{201A}', '\u{0192}', '\u{201E}', '\u{2026}', '\u{2020}', '\u{2021}',
    '\u{02C6}', '\u{2030}', '\u{0160}', '\u{2039}', '\u{0152}', '\u{8D}', '\u{017D}', '\u{8F}',
    '\u{90}', '\u{2018}', '\u{2019}', '\u{201C}', '\u{201D}', '\u{2022}', '\u{2013}', '\u{2014}',
    '\u{02DC}', '\u{2122}', '\u{0161}', '\u{203A}', '\u{0153}', '\u{9D}', '\u{017E}', '\u{0178}',
];

/// A UTF-8 file with fewer damaged characters than one in this many good ones is still UTF-8.
const MAX_DAMAGE: usize = 50;
/// UTF-16 without its mark: at least one byte in this many is zero, all on the same side.
const MAX_BYTES_PER_ZERO: usize = 8;

/// Reads `bytes` as UTF-8, UTF-16, an old Arabic code page or else Windows-1252. `language` is what
/// the provider calls the subtitle, empty when unknown.
pub(crate) fn decode_text(bytes: &[u8], language: &str) -> String {
    match bytes {
        [0xEF, 0xBB, 0xBF, rest @ ..] => String::from_utf8_lossy(rest).into_owned(),
        [0xFF, 0xFE, rest @ ..] => decode_utf16(rest, u16::from_le_bytes),
        [0xFE, 0xFF, rest @ ..] => decode_utf16(rest, u16::from_be_bytes),
        _ => utf16_without_mark(bytes)
            .or_else(|| utf8_text(bytes))
            .or_else(|| arabic_text(bytes, language))
            .unwrap_or_else(|| bytes.iter().map(|byte| windows_1252(*byte)).collect()),
    }
}

/// UTF-8, also when a download or an editor damaged a character of it.
fn utf8_text(bytes: &[u8]) -> Option<String> {
    let text = String::from_utf8_lossy(bytes);
    let damaged = text.matches('\u{FFFD}').count();
    let good = text.chars().filter(|c| !c.is_ascii()).count() - damaged;
    (damaged * MAX_DAMAGE <= good).then(|| text.into_owned())
}

/// UTF-16 is known by the zero half of its digits and line ends; no other text has zeros.
fn utf16_without_mark(bytes: &[u8]) -> Option<String> {
    let zeros = |side: usize| {
        bytes
            .iter()
            .skip(side)
            .step_by(2)
            .filter(|b| **b == 0)
            .count()
    };
    let (even, odd) = (zeros(0), zeros(1));
    let is_enough = |count: usize| count > 0 && count * MAX_BYTES_PER_ZERO >= bytes.len();
    if odd > even * 2 && is_enough(odd) {
        Some(decode_utf16(bytes, u16::from_le_bytes))
    } else if even > odd * 2 && is_enough(even) {
        Some(decode_utf16(bytes, u16::from_be_bytes))
    } else {
        None
    }
}

fn decode_utf16(bytes: &[u8], unit: fn([u8; 2]) -> u16) -> String {
    let units: Vec<u16> = bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| unit(*pair))
        .collect();
    String::from_utf16_lossy(&units)
}

fn windows_1252(byte: u8) -> char {
    match byte {
        0x80..=0x9F => WINDOWS_1252
            .get(usize::from(byte - 0x80))
            .copied()
            .unwrap_or('\u{FFFD}'),
        other => char::from(other),
    }
}

#[cfg(test)]
#[path = "text_encoding_tests.rs"]
mod tests;
