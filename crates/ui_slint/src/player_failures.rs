//! Sources that failed in the player while the open video plays.
//!
//! A stream check can pass and the host refuse the player seconds later (a file over its
//! download quota answers 403 from then on). Check results keep arriving while the video plays
//! and the open's list is rebuilt from them, so a failure has to be remembered apart from the
//! checks: otherwise the Sources menu offers the dead source again and fallback comes back to it.

use std::collections::HashSet;

use app_services::LinkHealth;
use playback_session::CheckedOpen;

/// Why a source that failed in the player shows as broken.
pub(crate) const FAILED_IN_PLAYER: &str = "failed in the player";

/// The addresses of the sources that failed in the player for the open video.
#[derive(Debug, Default, Clone)]
pub(crate) struct PlayerFailures {
    failed: HashSet<String>,
}

impl PlayerFailures {
    /// Remembers that the source at `url` failed in the player.
    pub(crate) fn record(&mut self, url: &str) {
        self.failed.insert(url.to_owned());
    }

    /// Forgets every failure (a different video is opening).
    pub(crate) fn clear(&mut self) {
        self.failed.clear();
    }

    /// `open` with every source that failed in the player marked broken, whatever its check said.
    pub(crate) fn apply(&self, mut open: CheckedOpen) -> CheckedOpen {
        for (link, health) in &mut open.links {
            if self.failed.contains(&link.url) {
                *health = Some(LinkHealth::Broken(FAILED_IN_PLAYER.to_owned()));
            }
        }
        open
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use app_services::{Decoding, SeekSupport};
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

    #[test]
    fn clear_forgets_the_failures_of_the_previous_video() {
        let mut failures = PlayerFailures::default();
        failures.record("https://quota.test/film.mkv");
        failures.clear();
        assert_eq!(broken(&failures.apply(open())), [false, false]);
    }
}
