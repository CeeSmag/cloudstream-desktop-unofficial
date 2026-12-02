//! Pure idle timer deciding when an inactive video player should be torn down to reclaim RAM.
//!
//! Leaving the player immediately frees frame buffers, GL textures, proxy, and UI state; the
//! underlying libmpv instance stays warm for [`IDLE_PLAYER_TEARDOWN_DELAY`] so switching episodes
//! or reopening a video is instant, then tears down cleanly if the viewer stays away.

use std::time::{Duration, Instant};

/// How long libmpv stays warm after exiting the player before being torn down.
pub(crate) const IDLE_PLAYER_TEARDOWN_DELAY: Duration = Duration::from_secs(60);

/// Generation-tagged idle countdown (pure; callers pass `Instant`).
#[derive(Debug, Default)]
pub(crate) struct IdlePlayerReaper {
    generation: u64,
    deadline: Option<Instant>,
}

impl IdlePlayerReaper {
    /// Starts the idle countdown from `now`, returning its generation token.
    pub(crate) fn arm(&mut self, now: Instant) -> u64 {
        self.arm_for(now, IDLE_PLAYER_TEARDOWN_DELAY)
    }

    /// Starts the idle countdown for a custom `delay` (used by unit tests).
    pub(crate) fn arm_for(&mut self, now: Instant, delay: Duration) -> u64 {
        self.generation += 1;
        self.deadline = Some(now + delay);
        self.generation
    }

    /// Cancels any pending teardown and invalidates previously issued tokens (new playback started).
    pub(crate) fn cancel(&mut self) {
        self.generation += 1;
        self.deadline = None;
    }

    /// Returns the due generation once `now` reaches the deadline, disarming the timer.
    pub(crate) fn take_due(&mut self, now: Instant) -> Option<u64> {
        let deadline = self.deadline?;
        if now < deadline {
            return None;
        }
        self.deadline = None;
        Some(self.generation)
    }

    /// True if `token` is still the latest generation (no playback started since it was issued).
    pub(crate) fn is_current(&self, token: u64) -> bool {
        self.generation == token
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arm_fires_once_after_delay_and_cancels_cleanly() {
        let mut reaper = IdlePlayerReaper::default();
        let start = Instant::now();
        let token = reaper.arm_for(start, Duration::from_secs(60));
        assert!(reaper.is_current(token));
        assert_eq!(reaper.take_due(start + Duration::from_secs(59)), None);
        assert_eq!(
            reaper.take_due(start + Duration::from_secs(60)),
            Some(token)
        );
        assert_eq!(
            reaper.take_due(start + Duration::from_secs(120)),
            None,
            "fires only once"
        );
        assert!(reaper.is_current(token));
    }

    #[test]
    fn cancel_invalidates_prior_token_and_disarms_timer() {
        let mut reaper = IdlePlayerReaper::default();
        let start = Instant::now();
        let token = reaper.arm(start);
        reaper.cancel();
        assert!(!reaper.is_current(token));
        assert_eq!(reaper.take_due(start + Duration::from_secs(120)), None);
    }
}
