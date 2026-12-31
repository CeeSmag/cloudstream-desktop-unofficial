//! What to do when the playing stream fails or ends.
//!
//! The Slint shell had neither: a failed source just stopped (the egui shell tried the next one),
//! and auto-advance was an empty stub. This is the rule, kept free of the player and the window so
//! every case can be tested: on failure try the next source that is not known to be broken, at most
//! [`MAX_FALLBACKS`] times per opened video, preferring sources that can skip ahead and never one
//! that can't when the viewer turned those off, and one without sound or of another video than the
//! title only when nothing else is left; when an episode ends, play the next one once (when
//! "Autoplay next episode" is on), else close the player.

use app_services::{LinkHealth, SeekSupport, SourceFlaw};

use player_api::PlaybackState;

/// Sources tried after a failure before giving up, per opened video.
pub(crate) const MAX_FALLBACKS: u32 = 3;

/// How each source of the open list fared in its check.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SourceCheck {
    Working,
    /// Works, but its host sends it only from its start: the player can't skip ahead in it.
    FromStartOnly,
    /// Works, but is a bad choice.
    Flawed {
        flaw: SourceFlaw,
        is_from_start: bool,
    },
    Broken,
    Unchecked,
}

impl SourceCheck {
    /// What the check (and the player) found out about a source.
    pub(crate) fn of(health: Option<&LinkHealth>) -> Self {
        let Some(health) = health else {
            return Self::Unchecked;
        };
        match (health.seek(), health.flaw()) {
            (None, _) => Self::Broken,
            (Some(seek), Some(flaw)) => Self::Flawed {
                flaw,
                is_from_start: seek == SeekSupport::FromStartOnly,
            },
            (Some(SeekSupport::Seekable), None) => Self::Working,
            (Some(SeekSupport::FromStartOnly), None) => Self::FromStartOnly,
        }
    }

    /// How late a fallback comes to it (the lowest first); `None` when it never does.
    fn fallback_rank(self, allow_from_start: bool) -> Option<u8> {
        match self {
            Self::Working | Self::Unchecked => Some(0),
            Self::FromStartOnly if allow_from_start => Some(1),
            Self::Flawed {
                flaw,
                is_from_start,
            } if allow_from_start || !is_from_start => match flaw {
                SourceFlaw::NoSound => Some(2),
                SourceFlaw::WrongLength => Some(3),
            },
            Self::FromStartOnly | Self::Flawed { .. } | Self::Broken => None,
        }
    }
}

/// What the screen knows when a status arrives.
#[derive(Debug, Clone)]
pub(crate) struct WatchInput<'a> {
    pub(crate) state: &'a PlaybackState,
    /// Index of the playing source.
    pub(crate) selected: usize,
    pub(crate) sources: &'a [SourceCheck],
    pub(crate) autoplay: bool,
    pub(crate) has_next_episode: bool,
    /// Whether sources that can't skip ahead may be played (Settings > Playback).
    pub(crate) allow_from_start: bool,
}

/// The step to take.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum WatchAction {
    Nothing,
    /// Play source `index` from the current position.
    TrySource(usize),
    PlayNextEpisode,
    /// Close the player (the video ended and nothing follows).
    ClosePlayer,
    /// Every attempt failed: close the player and say why.
    GiveUp(String),
}

/// Remembers what was already done for the opened video.
#[derive(Debug, Default)]
pub(crate) struct PlaybackWatch {
    fallbacks: u32,
    end_handled: bool,
    failure_handled: bool,
}

impl PlaybackWatch {
    /// A new video was opened (or another episode started).
    pub(crate) fn reset(&mut self) {
        *self = Self::default();
    }

    /// The step for the latest status.
    pub(crate) fn on_status(&mut self, input: &WatchInput<'_>) -> WatchAction {
        match input.state {
            PlaybackState::Failed(reason) => self.on_failure(input, reason),
            PlaybackState::Ended => self.on_end(input),
            // Loading clears the latch too: after TrySource the player often goes
            // Loading → Failed without Playing; without this, further fallbacks stall.
            PlaybackState::Playing | PlaybackState::Loading => {
                self.failure_handled = false;
                WatchAction::Nothing
            }
            _ => WatchAction::Nothing,
        }
    }

    /// How many more sources may be tried for this video.
    pub(crate) fn fallbacks_left(&self) -> usize {
        MAX_FALLBACKS.saturating_sub(self.fallbacks) as usize
    }

    /// Another source is tried because this one stays out of reach: counts towards the limit.
    pub(crate) fn note_fallback(&mut self) {
        self.fallbacks += 1;
    }

    fn on_failure(&mut self, input: &WatchInput<'_>, reason: &str) -> WatchAction {
        if self.failure_handled {
            return WatchAction::Nothing;
        }
        self.failure_handled = true;
        if self.fallbacks >= MAX_FALLBACKS {
            return WatchAction::GiveUp(format!("Playback failed: {reason}"));
        }
        match next_usable_source(input.sources, input.selected, input.allow_from_start) {
            Some(index) => {
                self.fallbacks += 1;
                WatchAction::TrySource(index)
            }
            None => WatchAction::GiveUp(format!(
                "Playback failed and no other source works: {reason}"
            )),
        }
    }

    fn on_end(&mut self, input: &WatchInput<'_>) -> WatchAction {
        if self.end_handled {
            return WatchAction::Nothing;
        }
        self.end_handled = true;
        if input.autoplay && input.has_next_episode {
            WatchAction::PlayNextEpisode
        } else {
            WatchAction::ClosePlayer
        }
    }
}

/// Marks the playing source broken so wrap-around fallback will not retry it.
pub(crate) fn mark_selected_broken(sources: &mut [SourceCheck], selected: usize) {
    if let Some(slot) = sources.get_mut(selected) {
        *slot = SourceCheck::Broken;
    }
}

/// The first source after `selected` (wrapping) that works or is unchecked; when there is none,
/// the first that can't skip ahead, if `allow_from_start`; when there is none either, a flawed one.
pub(crate) fn next_usable_source(
    sources: &[SourceCheck],
    selected: usize,
    allow_from_start: bool,
) -> Option<usize> {
    usable_sources(sources, selected, allow_from_start)
        .first()
        .copied()
}

/// Every source a fallback may come to, in that order.
pub(crate) fn usable_sources(
    sources: &[SourceCheck],
    selected: usize,
    allow_from_start: bool,
) -> Vec<usize> {
    let count = sources.len();
    let mut usable: Vec<(u8, usize)> = (1..count)
        .map(|step| (selected + step) % count)
        .filter_map(|index| Some((sources.get(index)?.fallback_rank(allow_from_start)?, index)))
        .collect();
    // A stable sort: the order of the list decides among equals.
    usable.sort_by_key(|(rank, _)| *rank);
    usable.into_iter().map(|(_, index)| index).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    use SourceCheck::{Broken, FromStartOnly, Unchecked, Working};

    fn input<'a>(state: &'a PlaybackState, sources: &'a [SourceCheck]) -> WatchInput<'a> {
        WatchInput {
            state,
            selected: 0,
            sources,
            autoplay: true,
            has_next_episode: true,
            allow_from_start: true,
        }
    }

    #[test]
    fn on_status_failure_prefers_a_later_source_that_can_skip_ahead() {
        let mut watch = PlaybackWatch::default();
        let failed = PlaybackState::Failed("403".into());
        let sources = [Working, FromStartOnly, Broken, Working];
        assert_eq!(
            watch.on_status(&input(&failed, &sources)),
            WatchAction::TrySource(3)
        );
    }

    #[test]
    fn on_status_failure_falls_back_to_a_source_that_cant_skip_ahead_only_when_allowed() {
        let failed = PlaybackState::Failed("403".into());
        let sources = [Working, Broken, FromStartOnly];
        let mut watch = PlaybackWatch::default();
        assert_eq!(
            watch.on_status(&input(&failed, &sources)),
            WatchAction::TrySource(2)
        );
        let mut watch = PlaybackWatch::default();
        let turned_off = WatchInput {
            allow_from_start: false,
            ..input(&failed, &sources)
        };
        assert!(matches!(
            watch.on_status(&turned_off),
            WatchAction::GiveUp(_)
        ));
    }

    #[test]
    fn on_status_failure_skips_broken_sources() {
        let mut watch = PlaybackWatch::default();
        let failed = PlaybackState::Failed("403".into());
        let sources = [Working, Broken, Unchecked, Working];
        assert_eq!(
            watch.on_status(&input(&failed, &sources)),
            WatchAction::TrySource(2)
        );
    }

    fn flawed(flaw: SourceFlaw) -> SourceCheck {
        SourceCheck::Flawed {
            flaw,
            is_from_start: false,
        }
    }

    #[test]
    fn next_usable_source_takes_a_flawed_one_only_when_nothing_else_is_left() {
        let (silent, other) = (flawed(SourceFlaw::NoSound), flawed(SourceFlaw::WrongLength));
        assert_eq!(
            next_usable_source(&[Broken, other, silent, FromStartOnly, Unchecked], 0, true),
            Some(4)
        );
        let sources = [Broken, other, silent, FromStartOnly];
        assert_eq!(next_usable_source(&sources, 0, true), Some(3));
        assert_eq!(next_usable_source(&sources, 0, false), Some(2));
        assert_eq!(next_usable_source(&[Broken, other], 0, false), Some(1));
        let from_start = SourceCheck::Flawed {
            flaw: SourceFlaw::NoSound,
            is_from_start: true,
        };
        assert_eq!(next_usable_source(&[Broken, from_start], 0, false), None);
        assert_eq!(next_usable_source(&[Broken, from_start], 0, true), Some(1));
    }

    #[test]
    fn source_check_says_what_the_check_and_the_player_found() {
        let working = |seek, flaw| LinkHealth::Working {
            size_bytes: None,
            subtitles: Vec::new(),
            seek,
            decoding: app_services::Decoding::default(),
            flaw,
        };
        let cases = [
            (working(SeekSupport::Seekable, None), Working),
            (working(SeekSupport::FromStartOnly, None), FromStartOnly),
            (
                working(SeekSupport::Seekable, Some(SourceFlaw::NoSound)),
                flawed(SourceFlaw::NoSound),
            ),
            (LinkHealth::Broken("HTTP 404".to_owned()), Broken),
        ];
        for (health, expected) in cases {
            assert_eq!(SourceCheck::of(Some(&health)), expected);
        }
        assert_eq!(SourceCheck::of(None), Unchecked);
    }

    #[test]
    fn on_status_same_failure_reported_twice_acts_once() {
        let mut watch = PlaybackWatch::default();
        let failed = PlaybackState::Failed("403".into());
        let sources = [Working, Working];
        assert_eq!(
            watch.on_status(&input(&failed, &sources)),
            WatchAction::TrySource(1)
        );
        assert_eq!(
            watch.on_status(&input(&failed, &sources)),
            WatchAction::Nothing
        );
    }

    #[test]
    fn on_status_loading_after_try_source_allows_another_fallback() {
        // TrySource puts mpv in Loading; if that source fails without ever Playing,
        // the next Failed must still fall over (not stay stuck on failure_handled).
        let mut watch = PlaybackWatch::default();
        let failed = PlaybackState::Failed("403".into());
        let loading = PlaybackState::Loading;
        let sources = [Working, Working, Working];
        assert_eq!(
            watch.on_status(&input(&failed, &sources)),
            WatchAction::TrySource(1)
        );
        assert_eq!(
            watch.on_status(&input(&loading, &sources)),
            WatchAction::Nothing
        );
        let second = WatchInput {
            selected: 1,
            ..input(&failed, &sources)
        };
        assert_eq!(watch.on_status(&second), WatchAction::TrySource(2));
    }

    #[test]
    fn on_status_gives_up_after_max_fallbacks() {
        let mut watch = PlaybackWatch::default();
        let failed = PlaybackState::Failed("dead".into());
        let playing = PlaybackState::Playing;
        let sources = [Working; 6];
        for _ in 0..MAX_FALLBACKS {
            assert!(matches!(
                watch.on_status(&input(&failed, &sources)),
                WatchAction::TrySource(_)
            ));
            watch.on_status(&input(&playing, &sources));
        }
        assert!(matches!(
            watch.on_status(&input(&failed, &sources)),
            WatchAction::GiveUp(_)
        ));
    }

    #[test]
    fn on_status_no_other_source_gives_up() {
        let mut watch = PlaybackWatch::default();
        let failed = PlaybackState::Failed("dead".into());
        assert!(matches!(
            watch.on_status(&input(&failed, &[Working])),
            WatchAction::GiveUp(_)
        ));
        let mut watch = PlaybackWatch::default();
        assert!(matches!(
            watch.on_status(&input(&failed, &[Working, Broken])),
            WatchAction::GiveUp(_)
        ));
    }

    #[test]
    fn mark_selected_broken_keeps_wrap_around_from_retrying_the_failed_url() {
        let mut sources = [Working, Working];
        let mut watch = PlaybackWatch::default();
        let failed = PlaybackState::Failed("dead".into());
        assert_eq!(
            watch.on_status(&input(&failed, &sources)),
            WatchAction::TrySource(1)
        );
        mark_selected_broken(&mut sources, 0);
        watch.on_status(&input(&PlaybackState::Loading, &sources));
        let second = WatchInput {
            selected: 1,
            ..input(&failed, &sources)
        };
        // Without marking, next_usable_source would wrap back to 0.
        assert!(
            matches!(watch.on_status(&second), WatchAction::GiveUp(_)),
            "the only other source already failed"
        );
        assert_eq!(next_usable_source(&sources, 1, true), None);
    }

    #[test]
    fn on_status_end_plays_next_once_or_closes() {
        let ended = PlaybackState::Ended;
        let mut watch = PlaybackWatch::default();
        assert_eq!(
            watch.on_status(&input(&ended, &[Working])),
            WatchAction::PlayNextEpisode
        );
        assert_eq!(
            watch.on_status(&input(&ended, &[Working])),
            WatchAction::Nothing
        );
        let mut watch = PlaybackWatch::default();
        let no_autoplay = WatchInput {
            autoplay: false,
            ..input(&ended, &[Working])
        };
        assert_eq!(watch.on_status(&no_autoplay), WatchAction::ClosePlayer);
        watch.reset();
        let last_episode = WatchInput {
            has_next_episode: false,
            ..input(&ended, &[Working])
        };
        assert_eq!(watch.on_status(&last_episode), WatchAction::ClosePlayer);
    }
}
