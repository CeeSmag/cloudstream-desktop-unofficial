//! A plugin's language the way the official app shows it: flag, a no-break space, then the name
//! ("🇬🇧 English"). Port of `SubtitleHelper.getNameNextToFlagEmoji` / `getFlagFromIso`.
//!
//! One intentional difference: the official app translates the name into the phone's language
//! (Java `Locale`); the desktop app is in English, so it shows the table's English name.

use crate::language_country::LANGUAGE_COUNTRIES;
use crate::language_table::{LanguageRow, LANGUAGES};

/// Flag shown for a known language that has no country (🇦🇦), as in the official app.
const UNKNOWN_FLAG: &str = "\u{1F1E6}\u{1F1E6}";
/// Keeps the flag and the name on one line.
const FLAG_NAME_SEPARATOR: char = '\u{a0}';
/// The regional indicator symbol for "A"; "B" is the next code point, and so on.
const REGIONAL_INDICATOR_A: u32 = 0x1F1E6;
/// Codes shorter than this are never looked up (the official rule).
const MIN_CODE_CHARS: usize = 2;

/// The column of the table a code is looked up in, in the official order.
type CodeColumn = fn(&LanguageRow) -> &'static str;

const LOOKUP_ORDER: [CodeColumn; 5] = [
    |row| row.ietf,
    |row| row.iso_639_1,
    |row| row.iso_639_3,
    |row| row.iso_639_2_b,
    |row| row.open_subtitles,
];

/// The language a code names: IETF tag, then ISO 639-1, 639-3, 639-2/B, then OpenSubtitles'
/// code, exact match ignoring case. Where two rows share a code the later one wins, as in the
/// official app's maps.
pub(crate) fn find_language(code: &str) -> Option<&'static LanguageRow> {
    let code = code.trim().to_lowercase();
    if code.chars().count() < MIN_CODE_CHARS {
        return None;
    }
    LOOKUP_ORDER.iter().find_map(|column| {
        LANGUAGES
            .iter()
            .rev()
            .find(|row| column(row).eq_ignore_ascii_case(&code))
    })
}

/// "🇬🇧\u{a0}English" for a known code, `None` for an unknown or empty one.
pub(crate) fn language_label(code: &str) -> Option<String> {
    let row = find_language(code)?;
    let flag = flag_of(row.ietf).unwrap_or_else(|| UNKNOWN_FLAG.to_owned());
    Some(format!("{flag}{FLAG_NAME_SEPARATOR}{}", row.name))
}

/// What to show for a code: its label, or the code itself when the table does not know it.
pub(crate) fn language_display(code: &str) -> String {
    language_label(code).unwrap_or_else(|| code.trim().to_owned())
}

/// One key per language, whatever code a plugin wrote (`hi`, `hin` -> `hi`): the table's IETF
/// tag in lowercase, or the code itself (trimmed, lowercase) when the table does not know it.
pub(crate) fn language_key(code: &str) -> String {
    find_language(code).map_or_else(|| code.trim().to_lowercase(), |row| row.ietf.to_lowercase())
}

/// What a language sorts by: its English name, or the code itself when unknown.
pub(crate) fn language_sort_name(code: &str) -> String {
    find_language(code).map_or_else(|| code.trim().to_lowercase(), |row| row.name.to_lowercase())
}

/// The flag of a language tag or two-letter country: the table's country for the tag, the
/// region of the tag (`pt-BR` -> BR), the tag itself as a country (`es` -> ES), then the table's
/// country for the region (`es-419` -> ES). The first candidate of two letters decides; it is a
/// flag only when both are letters A-Z. (The official early return for blank or one-letter tags
/// is left out: such a tag has no two-letter candidate, so it gets no flag either way.)
pub(crate) fn flag_of(tag: &str) -> Option<String> {
    let region = region_subtag(tag);
    let candidates = [
        country_for(tag),
        region.map(str::to_uppercase),
        Some(tag.to_uppercase()),
        region.and_then(country_for),
    ];
    let country = candidates
        .into_iter()
        .flatten()
        .find(|country| country.chars().count() == 2)?;
    flag_from_country(&country)
}

/// The table's country for a language or region code.
fn country_for(code: &str) -> Option<String> {
    let code = code.to_lowercase();
    LANGUAGE_COUNTRIES
        .iter()
        .rev()
        .find(|(language, _)| *language == code)
        .map(|(_, country)| (*country).to_owned())
}

/// The two- or three-character region at the end of a tag, after `-` or `_`.
fn region_subtag(tag: &str) -> Option<&str> {
    let (_, region) = tag.rsplit_once(['-', '_'])?;
    let length = region.chars().count();
    let is_region = (2..=3).contains(&length) && region.chars().all(|c| c.is_ascii_alphanumeric());
    is_region.then_some(region)
}

/// Two letters A-Z (any case) as the pair of regional indicators that draws their flag.
fn flag_from_country(country: &str) -> Option<String> {
    country
        .to_uppercase()
        .chars()
        .map(|letter| {
            letter
                .is_ascii_uppercase()
                .then(|| char::from_u32(REGIONAL_INDICATOR_A + u32::from(letter) - u32::from('A')))
                .flatten()
        })
        .collect()
}

#[cfg(test)]
#[path = "language_flag_tests.rs"]
mod tests;
