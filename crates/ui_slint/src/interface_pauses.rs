//! How often the interface stood still while a video was open. A picture that is drawn by the
//! interface stands still with it, so the log needs this to tell a busy app from a slow player.
//! Pure: the clock is passed in.

use std::time::{Duration, Instant};

/// A pause this long is seen: at 24 pictures a second it swallows at least one of them.
const NOTICEABLE: Duration = Duration::from_millis(80);

/// Measures the time between two rounds of a timer that runs about 60 times a second.
#[derive(Debug, Default)]
pub(crate) struct InterfacePauses {
    last_round: Option<Instant>,
    summary: PauseSummary,
}

/// What was measured while the player was open.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(crate) struct PauseSummary {
    /// How many pauses were long enough to see.
    pub(crate) noticeable: u32,
    pub(crate) longest: Duration,
}

impl InterfacePauses {
    /// Call on every round of the timer.
    pub(crate) fn note_round(&mut self, now: Instant) {
        let Some(last) = self.last_round.replace(now) else {
            return;
        };
        let gap = now.saturating_duration_since(last);
        self.summary.longest = self.summary.longest.max(gap);
        if gap >= NOTICEABLE {
            self.summary.noticeable = self.summary.noticeable.saturating_add(1);
        }
    }

    /// The figures so far; measuring starts again. `None` when the timer never ran.
    pub(crate) fn take_summary(&mut self) -> Option<PauseSummary> {
        self.last_round.take()?;
        Some(std::mem::take(&mut self.summary))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rounds(gaps_ms: &[u64]) -> Option<PauseSummary> {
        let mut pauses = InterfacePauses::default();
        let mut now = Instant::now();
        pauses.note_round(now);
        for gap in gaps_ms {
            now += Duration::from_millis(*gap);
            pauses.note_round(now);
        }
        pauses.take_summary()
    }

    #[test]
    fn a_steady_timer_has_no_noticeable_pause() {
        let summary = rounds(&[16, 16, 31, 79]);
        assert_eq!(
            summary,
            Some(PauseSummary {
                noticeable: 0,
                longest: Duration::from_millis(79),
            })
        );
    }

    #[test]
    fn long_gaps_are_counted_and_the_longest_is_kept() {
        let summary = rounds(&[16, 80, 16, 400, 200]);
        assert_eq!(
            summary,
            Some(PauseSummary {
                noticeable: 3,
                longest: Duration::from_millis(400),
            })
        );
    }

    #[test]
    fn a_player_that_never_opened_has_no_summary() {
        assert_eq!(InterfacePauses::default().take_summary(), None);
    }

    #[test]
    fn the_time_between_two_videos_is_not_a_pause() {
        let mut pauses = InterfacePauses::default();
        let start = Instant::now();
        pauses.note_round(start);
        assert!(pauses.take_summary().is_some());
        pauses.note_round(start + Duration::from_secs(600));
        assert_eq!(pauses.take_summary(), Some(PauseSummary::default()));
    }
}
