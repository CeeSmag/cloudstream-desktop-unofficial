//! Reads the index (`moov`) at the start of an MP4 file: which tracks it has and how long it is.
//! Big video sites serve picture and sound as separate files of this kind; the file with the
//! picture says so in its index, which is only a few hundred bytes.

use crate::source_flaw::HeadFacts;

/// One box and what follows it.
struct Mp4Box<'a> {
    kind: &'a [u8],
    /// Cut short where the data ends.
    body: &'a [u8],
    /// The data holds all of the body.
    is_whole: bool,
    rest: &'a [u8],
}

/// Whether a file starts like MP4.
pub(crate) fn is_mp4(head: &[u8]) -> bool {
    head.get(4..8) == Some(&b"ftyp"[..])
}

/// The number in the bytes of `bytes` that start at `at`.
fn number_at<const LENGTH: usize>(bytes: &[u8], at: usize) -> Option<u64> {
    let field = bytes.get(at..at.checked_add(LENGTH)?)?;
    Some(
        field
            .iter()
            .fold(0, |number, byte| (number << 8) | u64::from(*byte)),
    )
}

fn next_box(bytes: &[u8]) -> Option<Mp4Box<'_>> {
    let (header, size) = match number_at::<4>(bytes, 0)? {
        1 => (16, Some(number_at::<8>(bytes, 8)?)),
        // The box goes on to the end of the file, wherever that is.
        0 => (8, None),
        size => (8, Some(size)),
    };
    let content = bytes.get(header..)?;
    let wanted = match size {
        Some(size) => usize::try_from(size).ok()?.checked_sub(header)?,
        None => content.len(),
    };
    let (body, rest) = content.split_at_checked(wanted.min(content.len()))?;
    Some(Mp4Box {
        kind: bytes.get(4..8)?,
        body,
        is_whole: size.is_some() && wanted <= content.len(),
        rest,
    })
}

/// The boxes in `bytes`, one after the other; the last one may be cut short.
fn boxes(mut bytes: &[u8]) -> impl Iterator<Item = Mp4Box<'_>> {
    std::iter::from_fn(move || {
        let next = next_box(bytes)?;
        bytes = next.rest;
        Some(next)
    })
}

/// The whole box of this kind among the boxes in `bytes`.
fn find<'a>(bytes: &'a [u8], kind: &[u8; 4]) -> Option<&'a [u8]> {
    boxes(bytes)
        .find(|found| found.kind == kind)
        .filter(|found| found.is_whole)
        .map(|found| found.body)
}

/// What a file's first bytes prove about its sound and length.
pub(crate) fn mp4_facts(head: &[u8]) -> HeadFacts {
    let Some(index) = boxes(head).find(|found| found.kind == b"moov") else {
        return HeadFacts::default();
    };
    HeadFacts {
        has_no_sound: index.is_whole && lists_no_sound(index.body).unwrap_or(false),
        length_ms: length_in(index.body),
    }
}

/// Whether the tracks of a whole index are a picture and no sound; `None` when some of it cannot
/// be read.
fn lists_no_sound(index: &[u8]) -> Option<bool> {
    let mut left = index;
    let mut has_picture = false;
    while !left.is_empty() {
        let found = next_box(left).filter(|found| found.is_whole)?;
        left = found.rest;
        if found.kind != b"trak" {
            continue;
        }
        // The handler says what a track holds, after four bytes of version and four unused ones.
        let handler = find(find(found.body, b"mdia")?, b"hdlr")?;
        match handler.get(8..12)? {
            b"soun" => return Some(false),
            b"vide" => has_picture = true,
            _ => {}
        }
    }
    Some(has_picture)
}

/// The length the index gives, in milliseconds.
///
/// An index that goes on past the data still counts. In a file made of fragments its number may be
/// that of the first fragment only, but such an index holds next to nothing and is never cut.
fn length_in(index: &[u8]) -> Option<i64> {
    let header = find(index, b"mvhd")?;
    let has_long_times = has_long_times(header);
    let unit_at = if has_long_times { 20 } else { 12 };
    let units_per_second = number_at::<4>(header, unit_at)?;
    let units = match boxes(index).find(|found| found.kind == b"mvex") {
        Some(fragments) => length_of_fragments(fragments.body)?,
        None => time_at(header, unit_at + 4, has_long_times)?,
    };
    let length_ms = units.checked_mul(1_000)?.checked_div(units_per_second)?;
    i64::try_from(length_ms).ok().filter(|length| *length > 0)
}

/// The length of all fragments together, when the index says it.
fn length_of_fragments(fragments: &[u8]) -> Option<u64> {
    let total = find(fragments, b"mehd")?;
    time_at(total, 4, has_long_times(total))
}

/// Whether a box writes its times with eight bytes: its version says.
fn has_long_times(body: &[u8]) -> bool {
    body.first() == Some(&1)
}

/// The time at `at`; `None` for the number that means "unknown".
fn time_at(body: &[u8], at: usize, is_long: bool) -> Option<u64> {
    let (time, unknown) = if is_long {
        (number_at::<8>(body, at)?, u64::MAX)
    } else {
        (number_at::<4>(body, at)?, u64::from(u32::MAX))
    };
    (time != unknown).then_some(time)
}

#[cfg(test)]
#[path = "mp4_head_tests.rs"]
mod tests;
