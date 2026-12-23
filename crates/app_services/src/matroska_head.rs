//! Reads the track list at the start of a Matroska (MKV, WebM) file.

const EBML_MAGIC: [u8; 4] = [0x1A, 0x45, 0xDF, 0xA3];
const SEGMENT: u32 = 0x1853_8067;
const TRACKS: u32 = 0x1654_AE6B;
const TRACK_ENTRY: u32 = 0xAE;
/// What a track holds: [`VIDEO_TRACK`], audio, subtitles.
pub(crate) const TRACK_TYPE: u32 = 0x83;
/// The [`TRACK_TYPE`] of a video track.
pub(crate) const VIDEO_TRACK: u64 = 1;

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

/// The next element: its id, its body (cut short where the data ends) and what follows it.
fn next_element(bytes: &[u8]) -> Option<(u32, &[u8], &[u8])> {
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
    // Only the containers that lead to the tracks may be cut short by the end of the data; any
    // other element that is cut short is incomplete and not trusted.
    if wanted > content.len() && !matches!(id, SEGMENT | TRACKS) {
        return None;
    }
    let (body, rest) = content.split_at_checked(wanted.min(content.len()))?;
    Some((id, body, rest))
}

/// The elements in `bytes`, one after the other.
pub(crate) fn elements(mut bytes: &[u8]) -> impl Iterator<Item = (u32, &[u8])> + '_ {
    std::iter::from_fn(move || {
        let (id, body, rest) = next_element(bytes)?;
        bytes = rest;
        Some((id, body))
    })
}

fn children_of<'a>(
    parents: impl Iterator<Item = (u32, &'a [u8])>,
    wanted: u32,
) -> impl Iterator<Item = &'a [u8]> {
    parents
        .filter(move |(id, _)| *id == wanted)
        .map(|(_, body)| body)
}
