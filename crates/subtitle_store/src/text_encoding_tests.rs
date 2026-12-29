//! The byte strings were written by another program's encoders, not by the tables tested here.

use super::*;

const ARABIC: &str = "1\r\n00:00:01,000 --> 00:00:02,500\r\nمرحبًا، كيف حالك؟\r\n\r\n\
    2\r\n00:00:03,000 --> 00:00:04,000\r\n- لا أعرف. اسأل \"سامي\"!\r\n\r\n";
const ARABIC_1256: &[u8] = b"1\r\n00:00:01,000 --> 00:00:02,500\r\n\
    \xE3\xD1\xCD\xC8\xF0\xC7\xA1 \xDF\xED\xDD \xCD\xC7\xE1\xDF\xBF\r\n\r\n\
    2\r\n00:00:03,000 --> 00:00:04,000\r\n\
    - \xE1\xC7 \xC3\xDA\xD1\xDD. \xC7\xD3\xC3\xE1 \"\xD3\xC7\xE3\xED\"!\r\n\r\n";
const ARABIC_8859_6: &[u8] = b"1\r\n00:00:01,000 --> 00:00:02,500\r\n\
    \xE5\xD1\xCD\xC8\xEB\xC7\xAC \xE3\xEA\xE1 \xCD\xC7\xE4\xE3\xBF\r\n\r\n\
    2\r\n00:00:03,000 --> 00:00:04,000\r\n\
    - \xE4\xC7 \xC3\xD9\xD1\xE1. \xC7\xD3\xC3\xE4 \"\xD3\xC7\xE5\xEA\"!\r\n\r\n";
const PERSIAN: &str = "چرا اين کار را گفتي؟ نمي\u{200C}دانم.";
const PERSIAN_1256: &[u8] = b"\x8D\xD1\xC7 \xC7\xED\xE4 \x98\xC7\xD1 \xD1\xC7 \
    \x90\xDD\xCA\xED\xBF \xE4\xE3\xED\x9D\xCF\xC7\xE4\xE3.";

fn utf16(text: &str, mark: bool, unit: fn(u16) -> [u8; 2]) -> Vec<u8> {
    let mark = mark.then_some(0xFEFF);
    let units = mark.into_iter().chain(text.encode_utf16());
    units.flat_map(unit).collect()
}

#[test]
fn arabic_text_is_read_in_every_encoding_it_comes_in() {
    assert_eq!(decode_text(ARABIC.as_bytes(), ""), ARABIC);
    assert_eq!(decode_text(ARABIC_1256, ""), ARABIC, "Windows-1256");
    assert_eq!(decode_text(ARABIC_8859_6, ""), ARABIC, "ISO-8859-6");
    for mark in [true, false] {
        let little = utf16(ARABIC, mark, u16::to_le_bytes);
        let big = utf16(ARABIC, mark, u16::to_be_bytes);
        assert_eq!(decode_text(&little, ""), ARABIC, "UTF-16, mark: {mark}");
        assert_eq!(decode_text(&big, ""), ARABIC, "UTF-16 BE, mark: {mark}");
    }
}

#[test]
fn persian_letters_and_the_joiner_marks_are_read() {
    assert_eq!(decode_text(PERSIAN_1256, ""), PERSIAN);
    let marked = [b"\xFE".as_slice(), PERSIAN_1256, b"\xFD"].concat();
    assert_eq!(
        decode_text(&marked, ""),
        format!("\u{200F}{PERSIAN}\u{200E}")
    );
}

#[test]
fn a_few_words_are_enough_when_the_provider_says_arabic() {
    let yes = b"00:01.000 --> 00:02.000\n\xE4\xDA\xE3\n";
    for label in ["Arabic", "arabic [2]", "ar", "ara", "ar-SA", "العربية"] {
        assert!(decode_text(yes, label).ends_with("نعم\n"), "{label}");
    }
    assert!(
        !decode_text(yes, "German").contains('ن'),
        "too little to tell"
    );
}

#[test]
fn western_text_stays_western_even_with_a_wrong_label() {
    let samples: [(&[u8], &str); 5] = [
        (
            b"O\xF9 est-il all\xE9, d\xE9j\xE0 ? \xC0 l'\xE9cole, \xE7a va. L'\xE9t\xE9 dernier.",
            "Où est-il allé, déjà ? À l'école, ça va. L'été dernier.",
        ),
        (
            b"\xBFD\xF3nde est\xE1 el ni\xF1o? \xA1Ma\xF1ana! \xC9l tambi\xE9n.",
            "¿Dónde está el niño? ¡Mañana! Él también.",
        ),
        (
            b"\xDCber die Stra\xDFe ging der sch\xF6ne M\xF6nch. \xC4pfel f\xFCr \xC4rzte.",
            "Über die Straße ging der schöne Mönch. Äpfel für Ärzte.",
        ),
        (
            b"\xC5 g\xE5 p\xE5 do \xE4r inte s\xE5 l\xE4tt. \xC5\xC4\xD6 \xE5\xE4\xF6. \xC5h nej! \xC5!",
            "Å gå på do är inte så lätt. ÅÄÖ åäö. Åh nej! Å!",
        ),
        (
            b"N\xE3o, n\xE3o \xE9 poss\xEDvel. Situa\xE7\xE3o \xC7\xC3O!",
            "Não, não é possível. Situação ÇÃO!",
        ),
    ];
    for (bytes, text) in samples {
        assert_eq!(decode_text(bytes, ""), text);
        assert_eq!(decode_text(bytes, "Arabic"), text, "labelled Arabic");
    }
}

#[test]
fn other_scripts_are_not_taken_for_arabic() {
    let samples: [(&str, &[u8]); 7] = [
        ("Cyrillic", b"\xCF\xF0\xE8\xE2\xE5\xF2, \xEA\xE0\xEA \xE4\xE5\xEB\xE0? \xDF \xED\xE5 \xE7\xED\xE0\xFE, \xF7\xF2\xEE \xFD\xF2\xEE \xF2\xE0\xEA\xEE\xE5."),
        ("Cyrillic, KOI8", b"\xF0\xD2\xC9\xD7\xC5\xD4, \xCB\xC1\xCB \xC4\xC5\xCC\xC1? \xF1 \xCE\xC5 \xDA\xCE\xC1\xC0, \xDE\xD4\xCF \xDC\xD4\xCF \xD4\xC1\xCB\xCF\xC5."),
        ("Greek", b"\xC3\xE5\xE9\xDC \xF3\xEF\xF5, \xF4\xE9 \xEA\xDC\xED\xE5\xE9\xF2; \xC4\xE5\xED \xEE\xDD\xF1\xF9."),
        ("Hebrew", b"\xF9\xEC\xE5\xED, \xEE\xE4 \xF9\xEC\xE5\xEE\xEA? \xE0\xF0\xE9 \xEC\xE0 \xE9\xE5\xE3\xF2."),
        ("Chinese", b"\xC4\xE3\xBA\xC3\xA3\xAC\xC4\xE3\xD4\xDA\xD7\xF6\xCA\xB2\xC3\xB4\xA3\xBF\xCE\xD2\xB2\xBB\xD6\xAA\xB5\xC0\xD5\xE2\xCA\xC7\xCA\xB2\xC3\xB4\xA1\xA3"),
        ("Korean", b"\xBE\xC8\xB3\xE7\xC7\xCF\xBC\xBC\xBF\xE4 \xB9\xAB\xBE\xF9\xC0\xBB \xC7\xCF\xB0\xED \xC0\xD6\xBD\xC0\xB4\xCF\xB1\xEE"),
        ("Thai", b"\xCA\xC7\xD1\xCA\xB4\xD5 \xA4\xD8\xB3\xE0\xBB\xE7\xB9\xCD\xC2\xE8\xD2\xA7\xE4\xC3\xBA\xE9\xD2\xA7"),
    ];
    for (script, bytes) in samples {
        let text = decode_text(bytes, "");
        let arabic = text.chars().filter(|c| ('\u{600}'..='\u{6FF}').contains(c));
        assert_eq!(arabic.count(), 0, "{script}: {text}");
    }
}

#[test]
fn one_damaged_letter_does_not_spoil_a_utf8_file() {
    let mut bytes = ARABIC.repeat(3).into_bytes();
    let first = bytes.iter().position(|byte| *byte >= 0x80).expect("arabic");
    bytes.remove(first);
    let text = decode_text(&bytes, "");
    assert!(text.contains("كيف حالك؟"), "{text}");
    assert_eq!(text.matches('\u{FFFD}').count(), 1);
}

#[test]
fn odd_lengths_and_bytes_without_a_letter_never_fail() {
    assert_eq!(decode_text(b"", "ar"), "");
    assert_eq!(decode_text(b"\xFF\xFEa", "ar"), "");
    assert_eq!(decode_text(b"\x81\x8D\x9D", ""), "\u{81}\u{8D}\u{9D}");
    let every: Vec<u8> = (0..=255).collect();
    for label in ["", "ar"] {
        assert_eq!(decode_text(&every, label).chars().count(), every.len());
    }
}
