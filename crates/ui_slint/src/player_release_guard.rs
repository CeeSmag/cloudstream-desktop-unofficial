//! Pure generation guard for immediate non-blocking `libmpv` teardown on Layer 4 exit.
//!
//! Leaving the player immediately requests GL detach and background `libmpv` release. If the
//! viewer starts a new video before the GL detach callback runs, cancelling the guard invalidates
//! the prior token so the newly opened playback is never torn down.

/// Monotonic generation token coordinating GL detach with background `libmpv` release.
#[derive(Debug, Default)]
pub(crate) struct PlayerReleaseGuard {
    generation: u64,
}

impl PlayerReleaseGuard {
    /// Issues a new release token for an immediate Layer 4 exit.
    pub(crate) fn begin_release(&mut self) -> u64 {
        self.generation += 1;
        self.generation
    }

    /// Invalidates any in-flight release token when a new video opens or intra-player switch runs.
    pub(crate) fn cancel(&mut self) {
        self.generation += 1;
    }

    /// True if `token` is still the latest generation (no new playback started since exit).
    pub(crate) fn is_current(&self, token: u64) -> bool {
        self.generation == token
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn begin_release_issues_current_token_and_cancel_invalidates_it() {
        let mut guard = PlayerReleaseGuard::default();
        let first = guard.begin_release();
        assert!(guard.is_current(first));
        guard.cancel();
        assert!(!guard.is_current(first));
        let second = guard.begin_release();
        assert!(guard.is_current(second));
        assert!(!guard.is_current(first));
    }
}
