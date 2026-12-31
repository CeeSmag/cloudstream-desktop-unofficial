//! Reads what an HLS playlist or a DASH manifest says about the sound and the length of its stream.

use crate::source_flaw::HeadFacts;

/// Codec names (RFC 6381, the part before the first dot) of pictures.
const PICTURES: [&str; 12] = [
    "avc1", "avc3", "hvc1", "hev1", "dvh1", "dvhe", "dva1", "dvav", "av01", "vp08", "vp09", "vp9",
];
/// Codec names of subtitles inside a stream.
const SUBTITLES: [&str; 2] = ["wvtt", "stpp"];

/// Whether a list of codec names holds a picture and nothing that is or could be sound. A name
/// nobody knows could be sound.
fn names_only_pictures(codecs: &str) -> bool {
    let mut has_picture = false;
    for name in codecs.split(',') {
        let kind = name.trim().split('.').next().unwrap_or_default();
        let kind = kind.to_ascii_lowercase();
        if PICTURES.contains(&kind.as_str()) {
            has_picture = true;
        } else if !SUBTITLES.contains(&kind.as_str()) {
            return false;
        }
    }
    has_picture
}

/// What an HLS playlist proves; `is_whole` says that `text` is all of it.
pub(crate) fn hls_facts(text: &str, is_whole: bool) -> HeadFacts {
    if !is_whole {
        return HeadFacts::default();
    }
    HeadFacts {
        has_no_sound: offers_no_sound(text),
        length_ms: length_of_pieces(text),
    }
}

/// The attributes of every line with this tag.
fn tags<'a>(text: &'a str, tag: &'a str) -> impl Iterator<Item = &'a str> {
    text.lines()
        .filter_map(move |line| line.trim().strip_prefix(tag))
}

/// Whether every variant names its codecs, none of them is sound, and no sound is offered apart.
fn offers_no_sound(master: &str) -> bool {
    let offers_sound_apart = tags(master, "#EXT-X-MEDIA:")
        .any(|media| attribute(media, "TYPE").is_none_or(|kind| kind == "AUDIO"));
    let mut variants = tags(master, "#EXT-X-STREAM-INF:").peekable();
    variants.peek().is_some()
        && !offers_sound_apart
        && variants.all(|variant| {
            attribute(variant, "AUDIO").is_none()
                && attribute(variant, "CODECS").is_some_and(names_only_pictures)
        })
}

/// The value of one attribute of a tag (`NAME=value` or `NAME="value"`, separated by commas that
/// may also stand inside the quotes).
fn attribute<'a>(attributes: &'a str, wanted: &str) -> Option<&'a str> {
    let mut left = attributes;
    loop {
        let (name, value) = left.split_once('=')?;
        let (value, rest) = match value.strip_prefix('"') {
            Some(quoted) => {
                let (value, rest) = quoted.split_once('"')?;
                (value, rest.trim_start_matches(','))
            }
            None => value.split_once(',').unwrap_or((value, "")),
        };
        if name.trim() == wanted {
            return Some(value);
        }
        left = rest;
    }
}

/// The length of all pieces of a media playlist that is finished: without its end mark more
/// pieces may follow (a live stream).
fn length_of_pieces(media: &str) -> Option<i64> {
    media.lines().find(|line| line.trim() == "#EXT-X-ENDLIST")?;
    let mut seconds = 0.0;
    for piece in tags(media, "#EXTINF:") {
        let length = piece.split(',').next()?.trim().parse::<f64>().ok()?;
        seconds += length.max(0.0);
    }
    milliseconds(seconds)
}

/// What a DASH manifest proves; `is_whole` says that `text` is all of it.
pub(crate) fn dash_facts(text: &str, is_whole: bool) -> HeadFacts {
    HeadFacts {
        has_no_sound: is_whole && describes_no_sound(text),
        length_ms: length_of_manifest(text),
    }
}

/// Whether the manifest is whole, never speaks of audio, and every codec it names is a picture.
fn describes_no_sound(manifest: &str) -> bool {
    let mut codecs = manifest
        .split("codecs=")
        .skip(1)
        .map(|after| in_quotes(after).unwrap_or_default())
        .peekable();
    let is_finished = manifest.trim_end().ends_with("</MPD>");
    // A part kept elsewhere may hold the sound.
    let lower = manifest.to_ascii_lowercase();
    let could_have_more = lower.contains("audio") || lower.contains("xlink:href");
    is_finished && !could_have_more && codecs.peek().is_some() && codecs.all(names_only_pictures)
}

/// The length a manifest that does not change (`static`, the default) gives in its first tag.
fn length_of_manifest(manifest: &str) -> Option<i64> {
    let (_, tag) = manifest.split_once("<MPD")?;
    let (tag, _) = tag.split_once('>')?;
    let value = |name: &str| {
        tag.split_whitespace()
            .find_map(|word| word.strip_prefix(name))
            .and_then(in_quotes)
    };
    if value("type=") == Some("dynamic") {
        return None;
    }
    milliseconds(iso_seconds(value("mediaPresentationDuration=")?)?)
}

/// The text in the quotes, single or double, that `text` starts with.
fn in_quotes(text: &str) -> Option<&str> {
    let quote = text.chars().next().filter(|c| matches!(c, '"' | '\''))?;
    text.get(1..)?.split_once(quote).map(|(value, _)| value)
}

/// A length such as `PT1H32M5.2S` or `P0DT45M` in seconds; `None` for months and years, which have
/// no fixed length, and for anything odd.
fn iso_seconds(text: &str) -> Option<f64> {
    let (days, time) = text
        .strip_prefix('P')?
        .split_once('T')
        .unwrap_or((text.get(1..)?, ""));
    let days = sum_of_units(days, &[('D', 86_400.0)])?;
    let time = sum_of_units(time, &[('H', 3_600.0), ('M', 60.0), ('S', 1.0)])?;
    Some(days + time)
}

/// Adds up numbers that are each followed by the letter of their unit (`1H32M`).
fn sum_of_units(mut text: &str, units: &[(char, f64)]) -> Option<f64> {
    let mut seconds = 0.0;
    while !text.is_empty() {
        let at = text.find(|c: char| c.is_ascii_alphabetic())?;
        let (number, rest) = text.split_at_checked(at)?;
        let letter = rest.chars().next()?;
        let (_, factor) = units.iter().find(|(unit, _)| *unit == letter)?;
        seconds += number.parse::<f64>().ok()? * factor;
        text = rest.get(1..)?;
    }
    Some(seconds)
}

/// Seconds as whole milliseconds; `None` for nothing, endless and what is not a number.
fn milliseconds(seconds: f64) -> Option<i64> {
    let length_ms = seconds * 1_000.0;
    (length_ms >= 1.0 && length_ms < i64::MAX as f64).then_some(length_ms as i64)
}

#[cfg(test)]
#[path = "playlist_head_tests.rs"]
mod tests;
