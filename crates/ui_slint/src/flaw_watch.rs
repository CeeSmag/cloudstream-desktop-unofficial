//! What the app does when the source that plays turns out to be a bad choice: it has no sound, or
//! its length shows that it is another video than the title.
//!
//! The check finds many of these before anything starts (`app_services::SourceFlaw`); this is for
//! those only the player notices. A source the app chose itself is left for a better one, at most
//! [`MAX_CHANGES`] times per opened video: some old films really are silent, and so nothing can go
//! round in circles. A source the viewer picked is never taken away from them. Pure, so every case
//! is tested without a player; `bridge/source_flaws.rs` carries it out.

use app_services::{SourceFlaw, WrongLength};

/// How often the app leaves a bad source by itself, per opened video.
pub(crate) const MAX_CHANGES: u32 = 2;

/// Who chose the source that plays.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum ChosenBy {
    /// The opening, the fallback after a failure, or a change away from a bad source.
    #[default]
    App,
    /// The viewer, in the Sources menu or by accepting an offer.
    Viewer,
}

/// What is known against the stream that plays, and how the app came to it.
#[derive(Debug, Default)]
pub(crate) struct FlawWatch {
    changes: u32,
    chosen_by: ChosenBy,
    wanted_ms: i64,
    /// It showed something, so its position is one.
    has_played: bool,
    is_silent: bool,
    wrong_length: Option<WrongLength>,
}

impl FlawWatch {
    /// Another stream of the opened video starts. `wanted_ms` is where the viewer wants to be in
    /// the title, also when the stream itself has to start elsewhere.
    pub(crate) fn started(&mut self, chosen_by: ChosenBy, wanted_ms: i64) {
        *self = Self {
            changes: self.changes,
            chosen_by,
            wanted_ms,
            ..Self::default()
        };
    }

    /// The player says the stream is at `position_ms` (0 as long as it shows nothing).
    pub(crate) fn playing(&mut self, position_ms: i64) {
        self.has_played |= position_ms > 0;
    }

    /// Where the viewer is in the title, given the position on screen: another source goes on
    /// there. A stream that has shown nothing yet has no position, and one in another video says
    /// nothing about the title: then it is where the stream was wanted to start. Without this, a
    /// source that fails while it loads is followed by one from 0:00, which soon replaces the
    /// saved place.
    pub(crate) fn place(&self, position_ms: i64) -> i64 {
        let has_position = self.has_played || position_ms > 0;
        if has_position && self.wrong_length.is_none() {
            position_ms
        } else {
            self.wanted_ms
        }
    }

    /// Takes what the player says about the stream; returns a flaw that is new, each once.
    pub(crate) fn found(
        &mut self,
        is_silent: bool,
        wrong_length: Option<WrongLength>,
    ) -> Option<SourceFlaw> {
        let is_newly_silent = is_silent && !self.is_silent;
        let is_newly_wrong = wrong_length.is_some() && self.wrong_length.is_none();
        self.is_silent |= is_silent;
        self.wrong_length = self.wrong_length.or(wrong_length);
        if is_newly_wrong {
            Some(SourceFlaw::WrongLength)
        } else {
            is_newly_silent.then_some(SourceFlaw::NoSound)
        }
    }

    /// The worst that was found.
    pub(crate) fn flaw(&self) -> Option<SourceFlaw> {
        match (self.wrong_length, self.is_silent) {
            (Some(_), _) => Some(SourceFlaw::WrongLength),
            (None, true) => Some(SourceFlaw::NoSound),
            (None, false) => None,
        }
    }

    /// How the length of the stream is wrong.
    pub(crate) fn wrong_length(&self) -> Option<WrongLength> {
        self.wrong_length
    }

    /// Whether the app may leave the stream for a source with `flaw`, which must be better.
    pub(crate) fn may_leave_for(&self, flaw: Option<SourceFlaw>) -> bool {
        self.chosen_by == ChosenBy::App && self.changes < MAX_CHANGES && flaw < self.flaw()
    }

    /// The app leaves the stream for a better one: counts towards the limit.
    pub(crate) fn leave(&mut self) {
        self.changes += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use SourceFlaw::{NoSound, WrongLength as OtherVideo};
    use WrongLength::{TooLong, TooShort};

    fn silent(chosen_by: ChosenBy) -> FlawWatch {
        let mut watch = FlawWatch::default();
        watch.started(chosen_by, 0);
        assert_eq!(watch.found(true, None), Some(NoSound));
        watch
    }

    #[test]
    fn found_tells_each_flaw_of_a_stream_once() {
        let mut watch = FlawWatch::default();
        assert_eq!(watch.found(false, None), None);
        assert_eq!(watch.found(true, None), Some(NoSound));
        assert_eq!(watch.found(true, None), None);
        assert_eq!(watch.found(false, Some(TooShort)), Some(OtherVideo));
        assert_eq!(watch.found(true, Some(TooShort)), None);
        assert_eq!(watch.flaw(), Some(OtherVideo), "the worse of the two");
        watch.started(ChosenBy::App, 0);
        assert_eq!((watch.flaw(), watch.wrong_length()), (None, None));
        assert_eq!(watch.found(true, Some(TooLong)), Some(OtherVideo));
    }

    #[test]
    fn the_app_leaves_a_bad_source_only_for_a_better_one() {
        let watch = silent(ChosenBy::App);
        assert!(watch.may_leave_for(None));
        assert!(!watch.may_leave_for(Some(NoSound)));
        assert!(!watch.may_leave_for(Some(OtherVideo)));
        let mut watch = FlawWatch::default();
        assert!(!watch.may_leave_for(None), "nothing is wrong");
        watch.found(false, Some(TooShort));
        assert!(watch.may_leave_for(Some(NoSound)), "the film, if silent");
        assert!(!watch.may_leave_for(Some(OtherVideo)));
    }

    #[test]
    fn a_source_the_viewer_picked_is_never_left() {
        let watch = silent(ChosenBy::Viewer);
        assert!(!watch.may_leave_for(None));
    }

    #[test]
    fn a_video_whose_sources_are_all_silent_stays_after_two_changes() {
        let mut watch = silent(ChosenBy::App);
        for _ in 0..MAX_CHANGES {
            assert!(watch.may_leave_for(None));
            watch.leave();
            watch.started(ChosenBy::App, 4_000);
            watch.found(true, None);
        }
        assert!(!watch.may_leave_for(None));
        watch.started(ChosenBy::Viewer, 0);
        watch.started(ChosenBy::App, 0);
        watch.found(false, Some(TooShort));
        assert!(!watch.may_leave_for(None), "one limit for the whole video");
    }

    #[test]
    fn place_is_where_the_viewer_is_or_wanted_to_be() {
        let started = |found: Option<WrongLength>| {
            let mut watch = FlawWatch::default();
            watch.started(ChosenBy::App, 2_400_000);
            watch.found(true, found);
            watch
        };
        assert_eq!(started(None).place(2_403_000), 2_403_000);
        assert_eq!(started(Some(TooShort)).place(22_000), 2_400_000);
        assert_eq!(started(Some(TooLong)).place(2_403_000), 2_400_000);

        let mut watch = started(None);
        watch.playing(0);
        assert_eq!(watch.place(0), 2_400_000, "nothing was shown yet");
        watch.playing(2_400_100);
        assert_eq!(watch.place(0), 0, "the viewer went back to the start");
        watch.started(ChosenBy::App, 1_000);
        assert_eq!(watch.place(0), 1_000, "a new stream shows nothing at first");
    }
}
