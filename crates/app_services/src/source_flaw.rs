//! What makes a source that works a bad choice: it has no sound, or it is another video.
//!
//! The stream check reads the first bytes of every source anyway; what they prove about sound and
//! length is read from them here, without another request. Anything the bytes do not prove is
//! unknown and changes nothing. A deviation from the official app, which ranks by quality only.

use core_model::PlayableLink;
use extension_repo::{ProbeResponse, PROBE_BYTES};

use crate::matroska_head::{is_matroska, matroska_facts};
use crate::mp4_head::{is_mp4, mp4_facts};
use crate::playlist_head::{dash_facts, hls_facts};
use crate::title_length::ExpectedLength;

/// Why a source that works is played only when no better one does. The worse one is the greater.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SourceFlaw {
    /// It has a picture but no sound.
    NoSound,
    /// It is far too short or far too long for the title, so it is another video.
    WrongLength,
}

/// What the first bytes of a stream prove about it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct HeadFacts {
    /// It has a picture and surely no sound; `false` also when nothing tells.
    pub(crate) has_no_sound: bool,
    /// How long it is, in milliseconds.
    pub(crate) length_ms: Option<i64>,
}

fn facts_in(response: &ProbeResponse) -> HeadFacts {
    let head = response.head.as_slice();
    if is_matroska(head) {
        return matroska_facts(head);
    }
    if is_mp4(head) {
        return mp4_facts(head);
    }
    let text = String::from_utf8_lossy(head);
    let text = text.trim_start_matches('\u{feff}').trim_start();
    if text.starts_with("#EXTM3U") {
        hls_facts(text, is_whole(response))
    } else if text.starts_with("<?xml") || text.starts_with("<MPD") {
        dash_facts(text, is_whole(response))
    } else {
        HeadFacts::default()
    }
}

/// Whether the check read all the host had to send, and not only the start of it.
fn is_whole(response: &ProbeResponse) -> bool {
    let read = response.head.len() as u64;
    read < PROBE_BYTES && response.total_bytes.is_none_or(|total| total <= read)
}

/// What is wrong with `link`, whose host answered `response`, for a title of this length.
pub(crate) fn flaw_of(
    link: &PlayableLink,
    response: &ProbeResponse,
    expected: ExpectedLength,
) -> Option<SourceFlaw> {
    let facts = facts_in(response);
    let is_wrong_length = facts
        .length_ms
        .and_then(|length| expected.judge(length))
        .is_some();
    if is_wrong_length {
        return Some(SourceFlaw::WrongLength);
    }
    // Separate audio files bring the sound.
    (facts.has_no_sound && link.audio_tracks.is_empty()).then_some(SourceFlaw::NoSound)
}

#[cfg(test)]
#[path = "source_flaw_tests.rs"]
mod tests;
