//! Finds which subtitle languages a stream offers by reading the start of it: the track list of a
//! Matroska file, the subtitle renditions of an HLS master playlist, the text adaptation sets of
//! a DASH manifest. Streams that say nothing at the start (most MP4 files) yield nothing.

use crate::matroska_head::{elements, is_matroska, number_of, track_entries, TRACK_TYPE};

const LANGUAGE: u32 = 0x22_B59C;
const LANGUAGE_BCP47: u32 = 0x22_B59D;
const TRACK_NAME: u32 = 0x53_6E;
const SUBTITLE_TRACK: u64 = 17;
/// What a Matroska track without a language element is in.
const DEFAULT_MATROSKA_LANGUAGE: &str = "eng";

/// The languages of the subtitles inside a stream, as the stream names them (`eng`, `en`,
/// `English`), without repeats, judged from its first bytes.
pub(crate) fn subtitle_languages(head: &[u8]) -> Vec<String> {
    let found = if is_matroska(head) {
        matroska_languages(head)
    } else {
        let text = String::from_utf8_lossy(head);
        let text = text.trim_start();
        if text.starts_with("#EXTM3U") {
            hls_languages(text)
        } else if text.starts_with("<?xml") || text.starts_with("<MPD") {
            dash_languages(text)
        } else {
            Vec::new()
        }
    };
    let mut unique: Vec<String> = Vec::new();
    for language in found {
        if !unique
            .iter()
            .any(|seen| seen.eq_ignore_ascii_case(&language))
        {
            unique.push(language);
        }
    }
    unique
}

fn matroska_languages(head: &[u8]) -> Vec<String> {
    track_entries(head)
        .filter_map(subtitle_language_of_track)
        .collect()
}

/// The language of one Matroska track, if it is a subtitle track.
fn subtitle_language_of_track(entry: &[u8]) -> Option<String> {
    let (mut kind, mut language, mut bcp47, mut name) = (None, None, None, None);
    for (id, body) in elements(entry) {
        match id {
            TRACK_TYPE => kind = Some(number_of(body)),
            LANGUAGE => language = Some(text_of(body)),
            LANGUAGE_BCP47 => bcp47 = Some(text_of(body)),
            TRACK_NAME => name = Some(text_of(body)),
            _ => {}
        }
    }
    if kind != Some(SUBTITLE_TRACK) {
        return None;
    }
    let code = bcp47
        .or(language)
        .unwrap_or_else(|| DEFAULT_MATROSKA_LANGUAGE.to_owned());
    if matches!(code.to_ascii_lowercase().as_str(), "und" | "") {
        return name.filter(|name| !name.is_empty());
    }
    Some(code)
}

fn text_of(body: &[u8]) -> String {
    String::from_utf8_lossy(body)
        .trim_end_matches('\0')
        .trim()
        .to_owned()
}

/// The value of `name="..."` inside `text`.
fn attribute(text: &str, name: &str) -> Option<String> {
    let key = format!("{name}=\"");
    let start = text.find(&key)? + key.len();
    let rest = text.get(start..)?;
    Some(rest.get(..rest.find('"')?)?.to_owned())
}

fn hls_languages(text: &str) -> Vec<String> {
    text.lines()
        .filter(|line| line.starts_with("#EXT-X-MEDIA:") && line.contains("TYPE=SUBTITLES"))
        .filter_map(|line| attribute(line, "LANGUAGE").or_else(|| attribute(line, "NAME")))
        .collect()
}

fn dash_languages(text: &str) -> Vec<String> {
    text.split("<AdaptationSet")
        .skip(1)
        .filter_map(|chunk| chunk.split('>').next())
        .filter(|tag| {
            tag.contains("contentType=\"text\"")
                || tag.contains("mimeType=\"text/")
                || tag.contains("mimeType=\"application/ttml")
        })
        .filter_map(|tag| attribute(tag, "lang"))
        .collect()
}

#[cfg(test)]
#[path = "subtitle_scan_tests.rs"]
mod tests;
