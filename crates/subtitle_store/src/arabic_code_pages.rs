//! Recognises Arabic text (Persian and Urdu too) written in one of the two code pages from before
//! Unicode, Windows-1256 and ISO-8859-6, which look like Western letters when read as Windows-1252.
//!
//! What tells them apart: a Western file has its few letters above 0x7F between plain ones, an
//! Arabic file has whole words of them, and only letters its code page has. Other scripts have
//! whole words too, but use bytes that are no Arabic letter, or lack the most frequent one (alef).

/// Windows-1256, the bytes 0x80 to 0xFF.
const WINDOWS_1256: &str =
    "€پ‚ƒ„…†‡ˆ‰ٹ‹Œچژڈگ‘’“”•–—ک™ڑ›œ\u{200C}\u{200D}ں\u{A0}،¢£¤¥¦§¨©ھ«¬\u{AD}®¯\
    °±²³´µ¶·¸¹؛»¼½¾؟ہءآأؤإئابةتثجحخدذرزسشصض×طظعغـفقكàلâمنهوçèéêëىيîï\
    \u{64B}\u{64C}\u{64D}\u{64E}ô\u{64F}\u{650}÷\u{651}ù\u{652}ûü\u{200E}\u{200F}ے";
/// ISO-8859-6 from 0xC1 to 0xF2, where its letters are in Unicode's order.
const ISO_8859_6_LETTERS: std::ops::RangeInclusive<u8> = 0xC1..=0xF2;
const ALEF: char = '\u{627}';

/// At most this share of the bytes above 0x7F may be something no Arabic text has.
const MAX_FOREIGN_PERCENT: usize = 3;
/// At least this share of the letters must stand next to another Arabic letter.
const MIN_IN_WORDS_PERCENT: usize = 80;
/// Fewer letters than this prove nothing, unless the provider calls the file Arabic.
const MIN_LETTERS: usize = 12;
/// Arabic and Persian have about 13 % of plain alef; the scripts mistaken for them under 2 %.
const MIN_ALEF_PERCENT: usize = 4;

/// Languages written in Arabic letters, as providers name them.
const LANGUAGES: [&str; 13] = [
    "arabic",
    "ar",
    "ara",
    "العربية",
    "عربي",
    "persian",
    "farsi",
    "fa",
    "fas",
    "per",
    "urdu",
    "ur",
    "urd",
];

/// The text of `bytes` when it is Arabic in an old code page. `language` is the provider's label.
pub(crate) fn arabic_text(bytes: &[u8], language: &str) -> Option<String> {
    let windows: Vec<char> = WINDOWS_1256.chars().collect();
    let as_windows = |byte: u8| match byte {
        0..=0x7F => char::from(byte),
        _ => letter(&windows, byte),
    };
    let candidates = [
        read(bytes, &as_windows),
        read(bytes, &|byte| iso_8859_6(byte)),
    ];
    let best = candidates.into_iter().min_by_key(|read| read.foreign)?;
    best.is_arabic(is_arabic_language(language))
        .then_some(best.text)
}

fn letter(windows: &[char], byte: u8) -> char {
    let place = usize::from(byte.saturating_sub(0x80));
    windows.get(place).copied().unwrap_or('\u{FFFD}')
}

fn iso_8859_6(byte: u8) -> char {
    match byte {
        0..=0x7F | 0xA0 | 0xA4 | 0xAD => char::from(byte),
        0xAC => '،',
        0xBB => '؛',
        0xBF => '؟',
        // The gap in the block (after 0xDA) is one in Unicode as well.
        _ if ISO_8859_6_LETTERS.contains(&byte) && !(0xDB..=0xDF).contains(&byte) => {
            char::from_u32(u32::from(byte) - 0xC1 + 0x621).unwrap_or('\u{FFFD}')
        }
        _ => '\u{FFFD}',
    }
}

/// The bytes read in one code page, and what speaks for it.
struct Read {
    text: String,
    /// Bytes above 0x7F.
    high: usize,
    /// Of those, what no Arabic text has.
    foreign: usize,
    letters: usize,
    /// Letters with another one next to them.
    in_words: usize,
    alefs: usize,
}

fn read(bytes: &[u8], decode: &dyn Fn(u8) -> char) -> Read {
    let text: Vec<char> = bytes.iter().map(|byte| decode(*byte)).collect();
    let mut found = Read {
        text: String::new(),
        high: bytes.iter().filter(|byte| !byte.is_ascii()).count(),
        foreign: 0,
        letters: 0,
        in_words: 0,
        alefs: 0,
    };
    let is_letter_at = |place: Option<usize>| {
        place
            .and_then(|place| text.get(place))
            .is_some_and(|c| is_arabic_letter(*c))
    };
    for (place, &c) in text.iter().enumerate() {
        if is_arabic_letter(c) {
            let in_word = is_letter_at(place.checked_sub(1)) || is_letter_at(place.checked_add(1));
            found.letters += 1;
            found.in_words += usize::from(in_word);
            found.alefs += usize::from(c == ALEF);
        } else if !c.is_ascii() && !is_common_mark(c) {
            found.foreign += 1;
        }
    }
    found.text = text.into_iter().collect();
    found
}

impl Read {
    fn is_arabic(&self, is_labelled: bool) -> bool {
        let is_clean = self.foreign * 100 <= self.high * MAX_FOREIGN_PERCENT;
        let has_words =
            self.letters > 0 && self.in_words * 100 >= self.letters * MIN_IN_WORDS_PERCENT;
        let is_typical =
            self.letters >= MIN_LETTERS && self.alefs * 100 >= self.letters * MIN_ALEF_PERCENT;
        is_clean && has_words && (is_labelled || is_typical)
    }
}

/// Letters and the marks above and below them, with the Persian and Urdu ones.
fn is_arabic_letter(c: char) -> bool {
    matches!(c, '\u{621}'..='\u{652}' | '\u{679}'..='\u{6D2}')
}

/// What Arabic subtitles have besides letters: punctuation, direction marks, a degree or copyright.
fn is_common_mark(c: char) -> bool {
    matches!(
        c,
        '،' | '؛' | '؟' | '\u{A0}' | '\u{200C}'..='\u{200F}' | '«' | '»' | '‘' | '’'
    ) || matches!(
        c,
        '“' | '”' | '…' | '–' | '—' | '•' | '·' | '©' | '®' | '™' | '°'
    )
}

fn is_arabic_language(label: &str) -> bool {
    let word = label
        .split(|c: char| !c.is_alphabetic())
        .find(|w| !w.is_empty());
    word.is_some_and(|word| LANGUAGES.contains(&word.to_lowercase().as_str()))
}
