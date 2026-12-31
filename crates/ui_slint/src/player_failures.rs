//! Sources that failed in the player while the open video plays.
//!
//! A stream check can pass and the host refuse the player seconds later (a file over its
//! download quota answers 403 from then on). Check results keep arriving while the video plays
//! and the open's list is rebuilt from them, so a failure has to be remembered apart from the
//! checks: otherwise the Sources menu offers the dead source again and fallback comes back to it.
//! The same goes for a flaw only the player noticed: no sound, or another video than the title.

use std::collections::{HashMap, HashSet};

use app_services::{Decoding, LinkHealth, SeekSupport, SourceFlaw};
use playback_session::CheckedOpen;

/// Why a source that failed in the player shows as broken.
pub(crate) const FAILED_IN_PLAYER: &str = "failed in the player";

/// The addresses of the sources that failed or showed a flaw in the player for the open video.
#[derive(Debug, Default, Clone)]
pub(crate) struct PlayerFailures {
    failed: HashSet<String>,
    flawed: HashMap<String, SourceFlaw>,
}

impl PlayerFailures {
    /// Remembers that the source at `url` failed in the player.
    pub(crate) fn record(&mut self, url: &str) {
        self.failed.insert(url.to_owned());
    }

    /// Remembers what the player found wrong with the source at `url`; the worst counts.
    pub(crate) fn record_flaw(&mut self, url: &str, flaw: SourceFlaw) {
        let known = self.flawed.entry(url.to_owned()).or_insert(flaw);
        *known = flaw.max(*known);
    }

    /// Forgets everything (a different video is opening).
    pub(crate) fn clear(&mut self) {
        self.failed.clear();
        self.flawed.clear();
    }

    /// `open` with every source that failed in the player marked broken, and every flaw found
    /// there added, whatever the check said.
    pub(crate) fn apply(&self, mut open: CheckedOpen) -> CheckedOpen {
        for (link, health) in &mut open.links {
            if let Some(flaw) = self.flawed.get(&link.url) {
                add_flaw(health, *flaw);
            }
            if self.failed.contains(&link.url) {
                *health = Some(LinkHealth::Broken(FAILED_IN_PLAYER.to_owned()));
            }
        }
        open
    }
}

/// Adds a flaw the player found: the stream plays, so one that was not checked works too.
fn add_flaw(health: &mut Option<LinkHealth>, found: SourceFlaw) {
    match health {
        Some(LinkHealth::Working { flaw, .. }) => *flaw = (*flaw).max(Some(found)),
        Some(LinkHealth::Broken(_)) => {}
        None => {
            *health = Some(LinkHealth::Working {
                size_bytes: None,
                subtitles: Vec::new(),
                seek: SeekSupport::default(),
                decoding: Decoding::default(),
                flaw: Some(found),
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use core_model::PlayableLink;

    fn link(name: &str) -> PlayableLink {
        PlayableLink {
            url: format!("https://{name}.test/film.mkv"),
            ..PlayableLink::default()
        }
    }

    fn working() -> Option<LinkHealth> {
        Some(LinkHealth::Working {
            size_bytes: None,
            subtitles: Vec::new(),
            seek: SeekSupport::Seekable,
            decoding: Decoding::default(),
            flaw: None,
        })
    }

    fn open() -> CheckedOpen {
        CheckedOpen {
            links: vec![(link("quota"), working()), (link("fine"), working())],
            play_index: Some(0),
            subtitles: Vec::new(),
        }
    }

    fn broken(open: &CheckedOpen) -> Vec<bool> {
        open.links
            .iter()
            .map(|(_, health)| matches!(health, Some(LinkHealth::Broken(_))))
            .collect()
    }

    #[test]
    fn apply_marks_only_the_sources_that_failed_in_the_player_broken() {
        let mut failures = PlayerFailures::default();
        assert_eq!(broken(&failures.apply(open())), [false, false]);
        failures.record("https://quota.test/film.mkv");
        assert_eq!(broken(&failures.apply(open())), [true, false]);
    }

    fn flaws(open: &CheckedOpen) -> Vec<Option<SourceFlaw>> {
        open.links
            .iter()
            .map(|(_, health)| health.as_ref().and_then(LinkHealth::flaw))
            .collect()
    }

    #[test]
    fn apply_adds_the_flaws_found_in_the_player_and_keeps_the_worst() {
        let mut failures = PlayerFailures::default();
        failures.record_flaw("https://quota.test/film.mkv", SourceFlaw::WrongLength);
        failures.record_flaw("https://quota.test/film.mkv", SourceFlaw::NoSound);
        let seen = failures.apply(open());
        assert_eq!(flaws(&seen), [Some(SourceFlaw::WrongLength), None]);
        assert_eq!(broken(&seen), [false, false], "it still plays");

        failures.record("https://quota.test/film.mkv");
        assert_eq!(broken(&failures.apply(open())), [true, false]);
    }

    #[test]
    fn a_source_nobody_checked_that_played_without_sound_works_and_is_flawed() {
        let mut unchecked = open();
        unchecked.links[0].1 = None;
        let mut failures = PlayerFailures::default();
        failures.record_flaw("https://quota.test/film.mkv", SourceFlaw::NoSound);
        let seen = failures.apply(unchecked);
        assert_eq!(flaws(&seen), [Some(SourceFlaw::NoSound), None]);
    }

    #[test]
    fn clear_forgets_the_failures_of_the_previous_video() {
        let mut failures = PlayerFailures::default();
        failures.record("https://quota.test/film.mkv");
        failures.record_flaw("https://fine.test/film.mkv", SourceFlaw::NoSound);
        failures.clear();
        assert_eq!(broken(&failures.apply(open())), [false, false]);
        assert_eq!(flaws(&failures.apply(open())), [None, None]);
    }
}
