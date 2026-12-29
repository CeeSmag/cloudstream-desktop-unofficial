//! What is done for a stream this PC does not keep up with: first the pictures are drawn smaller,
//! when the graphics card does the work; when that is not possible, or does not help, the viewer
//! is told. The full size comes back by itself.
//!
//! Pure: `health_watch` reports what it sees and carries out the answer.

use std::time::{Duration, Instant};

/// How long smaller pictures stay before the full size is tried again; twice as long each time it
/// turns out to be too much still, so a film on a slow PC is not disturbed over and over.
const FIRST_PATIENCE: Duration = Duration::from_secs(5 * 60);

/// What to do now.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct Step {
    /// Draw smaller pictures (true) or full ones (false); `None` leaves the size as it is.
    pub(crate) smaller: Option<bool>,
    /// Tell the viewer that this PC does not keep up.
    pub(crate) tell: bool,
}

/// The state of one stream; a new stream starts with a new one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct PlaybackRelief {
    /// When the full size is tried again; set while pictures are drawn smaller.
    full_again: Option<Instant>,
    patience: Duration,
    /// Smaller pictures stuttered too: drawing is not what this PC is too slow for.
    is_no_help: bool,
    is_told: bool,
}

impl Default for PlaybackRelief {
    fn default() -> Self {
        Self {
            full_again: None,
            patience: FIRST_PATIENCE,
            is_no_help: false,
            is_told: false,
        }
    }
}

impl PlaybackRelief {
    pub(crate) fn is_smaller(&self) -> bool {
        self.full_again.is_some()
    }

    /// The stream stutters. `can_be_smaller`: the graphics card decodes it, and smaller pictures
    /// would be less work.
    pub(crate) fn fell_behind(&mut self, now: Instant, can_be_smaller: bool) -> Step {
        if self.full_again.take().is_some() {
            self.is_no_help = true;
            return self.tell(Some(false));
        }
        if !can_be_smaller || self.is_no_help {
            return self.tell(None);
        }
        self.full_again = Some(now + self.patience);
        self.patience *= 2;
        Step {
            smaller: Some(true),
            tell: false,
        }
    }

    /// Time went by: true when the full size should be tried again.
    pub(crate) fn wants_full_again(&mut self, now: Instant) -> bool {
        let is_due = self.full_again.is_some_and(|at| now >= at);
        if is_due {
            self.full_again = None;
        }
        is_due
    }

    /// Tells the viewer, once per stream.
    fn tell(&mut self, smaller: Option<bool>) -> Step {
        let tell = !std::mem::replace(&mut self.is_told, true);
        Step { smaller, tell }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MINUTE: Duration = Duration::from_secs(60);
    const TELL: Step = Step {
        smaller: None,
        tell: true,
    };
    const DRAW_SMALLER: Step = Step {
        smaller: Some(true),
        tell: false,
    };

    #[test]
    fn a_pc_too_slow_to_decode_is_told_about_once() {
        let mut relief = PlaybackRelief::default();
        let now = Instant::now();
        assert_eq!(relief.fell_behind(now, false), TELL);
        assert_eq!(relief.fell_behind(now, false), Step::default());
        assert!(!relief.wants_full_again(now + 100 * MINUTE));
    }

    #[test]
    fn a_slow_graphics_card_draws_smaller_pictures_before_anyone_is_told() {
        let mut relief = PlaybackRelief::default();
        let now = Instant::now();
        assert_eq!(relief.fell_behind(now, true), DRAW_SMALLER);
        assert!(relief.is_smaller());
        assert!(!relief.wants_full_again(now + 4 * MINUTE));
        assert!(relief.wants_full_again(now + 5 * MINUTE));
        assert!(!relief.is_smaller());
        assert!(!relief.wants_full_again(now + 6 * MINUTE), "asked once");
    }

    #[test]
    fn smaller_pictures_that_do_not_help_are_given_up_for_good() {
        let mut relief = PlaybackRelief::default();
        let now = Instant::now();
        assert_eq!(relief.fell_behind(now, true), DRAW_SMALLER);
        let full_and_tell = Step {
            smaller: Some(false),
            tell: true,
        };
        assert_eq!(relief.fell_behind(now, true), full_and_tell);
        assert_eq!(relief.fell_behind(now, true), Step::default());
        assert!(!relief.is_smaller());
    }

    #[test]
    fn the_full_size_is_tried_less_often_each_time_it_is_too_much() {
        let mut relief = PlaybackRelief::default();
        let mut now = Instant::now();
        for minutes in [5, 10, 20] {
            assert_eq!(relief.fell_behind(now, true), DRAW_SMALLER);
            assert!(!relief.wants_full_again(now + (minutes - 1) * MINUTE));
            now += minutes * MINUTE;
            assert!(relief.wants_full_again(now), "after {minutes} minutes");
        }
    }
}
