//! Reads the track list and the length at the start of a Matroska (MKV, WebM) file.

use crate::source_flaw::HeadFacts;

const EBML_MAGIC: [u8; 4] = [0x1A, 0x45, 0xDF, 0xA3];
const SEGMENT: u32 = 0x1853_8067;
const INFO: u32 = 0x1549_A966;
/// How many nanoseconds one unit of [`DURATION`] is, and how many when the file does not say.
const TIMESTAMP_SCALE: u32 = 0x002A_D7B1;
const USUAL_TIMESTAMP_SCALE: u64 = 1_000_000;
const DURATION: u32 = 0x4489;
const TRACKS: u32 = 0x1654_AE6B;
const TRACK_ENTRY: u32 = 0xAE;
/// What a track holds: [`VIDEO_TRACK`], audio, subtitles.
pub(crate) const TRACK_TYPE: u32 = 0x83;
/// The [`TRACK_TYPE`] of a video track.
pub(crate) const VIDEO_TRACK: u64 = 1;
/// The [`TRACK_TYPE`]s that carry sound: audio, and "complex" (picture and sound in one).
const TRACKS_WITH_SOUND: [u64; 2] = [2, 3];

/// Whether a file starts like Matroska.
pub(crate) fn is_matroska(head: &[u8]) -> bool {
    head.starts_with(&EBML_MAGIC)
}

/// The body of an element that holds a number.
pub(crate) fn number_of(body: &[u8]) -> u64 {
    body.iter()
        .fold(0, |number, byte| (number << 8) | u64::from(*byte))
}

/// The tracks a file names in its first bytes.
pub(crate) fn track_entries(head: &[u8]) -> impl Iterator<Item = &[u8]> {
    let segments = children_of(elements(head), SEGMENT);
    let tracks = segments.flat_map(|segment| children_of(elements(segment), TRACKS));
    tracks.flat_map(|list| children_of(elements(list), TRACK_ENTRY))
}

/// Reads an EBML variable-length number. With `keep_marker` the length bits stay in the value
/// (element ids); without, they are removed (sizes). Returns the value and how many bytes it took.
fn read_vint(bytes: &[u8], keep_marker: bool) -> Option<(u64, usize)> {
    let first = *bytes.first()?;
    let length = first.leading_zeros() as usize + 1;
    if length > 8 {
        return None;
    }
    let marker_free = if length == 8 {
        0
    } else {
        first & (0xFF >> length)
    };
    let mut value = u64::from(if keep_marker { first } else { marker_free });
    for byte in bytes.get(1..length)? {
        value = (value << 8) | u64::from(*byte);
    }
    Some((value, length))
}

/// One element and what follows it.
struct Element<'a> {
    id: u32,
    /// Cut short where the data ends.
    body: &'a [u8],
    /// The data holds all of the body.
    is_whole: bool,
    rest: &'a [u8],
}

fn next_element(bytes: &[u8]) -> Option<Element<'_>> {
    let (id, id_length) = read_vint(bytes, true)?;
    let after_id = bytes.get(id_length..)?;
    let (size, size_length) = read_vint(after_id, false)?;
    let content = after_id.get(size_length..)?;
    let unknown_size = size == (1u64 << (7 * size_length)) - 1;
    let id = u32::try_from(id).ok()?;
    let wanted = if unknown_size {
        content.len()
    } else {
        usize::try_from(size).unwrap_or(usize::MAX)
    };
    let is_whole = !unknown_size && wanted <= content.len();
    // Only the containers that lead to the tracks may be cut short by the end of the data; any
    // other element that is cut short is incomplete and not trusted.
    if wanted > content.len() && !matches!(id, SEGMENT | TRACKS) {
        return None;
    }
    let (body, rest) = content.split_at_checked(wanted.min(content.len()))?;
    Some(Element {
        id,
        body,
        is_whole,
        rest,
    })
}

/// The elements in `bytes`, one after the other.
pub(crate) fn elements(mut bytes: &[u8]) -> impl Iterator<Item = (u32, &[u8])> + '_ {
    std::iter::from_fn(move || {
        let element = next_element(bytes)?;
        bytes = element.rest;
        Some((element.id, element.body))
    })
}

/// Every element in `bytes`; `None` when some of them cannot be read or is cut short.
fn all_elements(mut bytes: &[u8]) -> Option<Vec<(u32, &[u8])>> {
    let mut found = Vec::new();
    while !bytes.is_empty() {
        let element = next_element(bytes).filter(|element| element.is_whole)?;
        found.push((element.id, element.body));
        bytes = element.rest;
    }
    Some(found)
}

/// What a file's first bytes prove about its sound and length.
pub(crate) fn matroska_facts(head: &[u8]) -> HeadFacts {
    let Some(segment) = children_of(elements(head), SEGMENT).next() else {
        return HeadFacts::default();
    };
    HeadFacts {
        has_no_sound: lists_no_sound(segment).unwrap_or(false),
        length_ms: children_of(elements(segment), INFO).find_map(length_in),
    }
}

/// Whether the track list holds a picture but no sound; `None` when the data has none, only the
/// start of it, or an odd one.
fn lists_no_sound(mut segment: &[u8]) -> Option<bool> {
    let list = loop {
        let element = next_element(segment)?;
        if element.id == TRACKS {
            break element.is_whole.then_some(element.body)?;
        }
        segment = element.rest;
    };
    let mut has_picture = false;
    for (id, entry) in all_elements(list)? {
        if id != TRACK_ENTRY {
            continue;
        }
        let kind = children_of(all_elements(entry)?.into_iter(), TRACK_TYPE)
            .next()
            .map(number_of)?;
        if TRACKS_WITH_SOUND.contains(&kind) {
            return Some(false);
        }
        has_picture |= kind == VIDEO_TRACK;
    }
    Some(has_picture)
}

/// The length an info element gives, in milliseconds.
fn length_in(info: &[u8]) -> Option<i64> {
    let (mut scale, mut units) = (USUAL_TIMESTAMP_SCALE, None);
    for (id, body) in elements(info) {
        match id {
            TIMESTAMP_SCALE => scale = number_of(body),
            DURATION => units = real_number_of(body),
            _ => {}
        }
    }
    let length_ms = units? * scale as f64 / 1_000_000.0;
    // Not a number, nothing or endless: no length.
    (length_ms >= 1.0 && length_ms < i64::MAX as f64).then_some(length_ms as i64)
}

/// The body of an element that holds a real number.
fn real_number_of(body: &[u8]) -> Option<f64> {
    if let Ok(bytes) = <[u8; 4]>::try_from(body) {
        return Some(f64::from(f32::from_be_bytes(bytes)));
    }
    <[u8; 8]>::try_from(body).ok().map(f64::from_be_bytes)
}

fn children_of<'a>(
    parents: impl Iterator<Item = (u32, &'a [u8])>,
    wanted: u32,
) -> impl Iterator<Item = &'a [u8]> {
    parents
        .filter(move |(id, _)| *id == wanted)
        .map(|(_, body)| body)
}

#[cfg(test)]
#[path = "matroska_head_tests.rs"]
mod tests;
