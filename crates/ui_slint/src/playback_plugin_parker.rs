//! Pure 20-second playback-idle grace timer for parking idle plugin JVMs during video playback.
//!
//! Armed once source discovery/checking finishes while the player is open, so short seeks,
//! immediate source switches, or live refreshes keep the plugin warm, while long uninterrupted
//! watching reclaims ~120–180 MiB per idle JVM.

use std::time::{Duration, Instant};

/// Grace period after playback starts and source discovery settles before parking idle plugins.
pub(crate) const PLAYBACK_PARK_GRACE: Duration = Duration::from_secs(20);
/// Grace period after entering Layer 4 playback before stopping the idle Cloudflare helper.
pub(crate) const HELPER_PARK_GRACE: Duration = Duration::from_secs(5);

/// Deterministic state machine tracking a single pending idle-plugin park deadline.
#[derive(Debug, Default)]
pub(crate) struct PlaybackPluginParker {
    deadline: Option<Instant>,
}

impl PlaybackPluginParker {
    /// Schedules idle plugin parking `PLAYBACK_PARK_GRACE` from `now`.
    pub(crate) fn arm(&mut self, now: Instant) {
        self.deadline = Some(now + PLAYBACK_PARK_GRACE);
    }

    /// Schedules parking `grace` from `now`.
    pub(crate) fn arm_for(&mut self, now: Instant, grace: Duration) {
        self.deadline = Some(now + grace);
    }

    /// Cancels any pending park timer (leaving the player, starting a refresh, or switching items).
    pub(crate) fn cancel(&mut self) {
        self.deadline = None;
    }

    /// Returns `true` once when the grace period has elapsed, disarming the timer.
    pub(crate) fn take_due(&mut self, now: Instant) -> bool {
        let Some(deadline) = self.deadline else {
            return false;
        };
        if now < deadline {
            return false;
        }
        self.deadline = None;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unarmed_never_fires() {
        let mut parker = PlaybackPluginParker::default();
        assert!(!parker.take_due(Instant::now()));
    }

    #[test]
    fn fires_once_after_grace_period() {
        let start = Instant::now();
        let mut parker = PlaybackPluginParker::default();
        parker.arm(start);
        assert!(!parker.take_due(start + Duration::from_secs(19)));
        assert!(parker.take_due(start + PLAYBACK_PARK_GRACE));
        assert!(!parker.take_due(start + Duration::from_secs(60)));
    }

    #[test]
    fn cancel_prevents_firing() {
        let start = Instant::now();
        let mut parker = PlaybackPluginParker::default();
        parker.arm(start);
        parker.cancel();
        assert!(!parker.take_due(start + Duration::from_secs(60)));
    }
}
