//! Decides for which of the viewer's languages the open video has no subtitle, so that one is looked
//! for online. Pure: the bridge hands in what it sees at every look at the player.

use std::time::Duration;

use player_api::{Language, MediaTrack, TrackKind};

/// How long a provider's search that still runs may bring nothing for a language before it is looked
/// for elsewhere. Providers announce subtitles with or before their first links, which are there when
/// the video starts; the search itself can go on for a minute.
pub(crate) const PATIENCE: Duration = Duration::from_secs(20);

/// What is known of one preferred language.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct LanguageFacts {
    /// A file is ready, or the video itself has a track.
    pub(crate) is_there: bool,
    /// A file is on its way; it may still fail.
    pub(crate) is_coming: bool,
}

/// What to do now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Decision {
    /// Positions of the languages to look for online.
    pub(crate) missing: Vec<usize>,
    /// Nothing can change any more: every language is there or was looked for.
    pub(crate) is_final: bool,
}

/// Decides for a video that plays. `playing_for` is how long it has, `is_search_over` whether the
/// provider said that no more subtitles come.
pub(crate) fn decide(
    languages: &[LanguageFacts],
    is_search_over: bool,
    playing_for: Duration,
) -> Decision {
    let may_look = is_search_over || playing_for >= PATIENCE;
    let is_open = |facts: &LanguageFacts| !facts.is_there;
    let missing = languages
        .iter()
        .enumerate()
        .filter(|(_, facts)| may_look && is_open(facts) && !facts.is_coming)
        .map(|(position, _)| position)
        .collect();
    Decision {
        missing,
        is_final: may_look
            && !languages
                .iter()
                .any(|facts| is_open(facts) && facts.is_coming),
    }
}

/// Whether the video file itself has a subtitle in `language` that covers what is said.
pub(crate) fn has_track_inside(tracks: &[MediaTrack], language: &Language) -> bool {
    tracks.iter().any(|track| {
        track.kind == TrackKind::Subtitle
            && !track.external
            && track.is_language(language)
            && !is_partial(&track.title)
    })
}

/// A track that only translates signs, songs or a few foreign lines.
fn is_partial(title: &str) -> bool {
    let title = title.to_lowercase();
    let says = |words: &[&str]| words.iter().any(|word| title.contains(word));
    says(&["forced", "signs", "songs"]) && !says(&["full", "dialog"])
}

#[cfg(test)]
#[path = "missing_subtitles_tests.rs"]
mod tests;
