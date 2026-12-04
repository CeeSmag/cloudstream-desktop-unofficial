//! When the operating system should be prevented from dimming, blanking, or sleeping.
//!
//! In embedded mode (`vo=libmpv`), `libmpv` has no native window and therefore does not inhibit
//! OS idle timers. This pure policy decides whether the wake lock should be held from the player
//! screen's visibility and [`PlaybackState`], and remembers the last applied state so OS IPC is
//! called only on transitions.

use player_api::PlaybackState;

/// The OS stays awake while the player screen is open and actively loading or playing (including
/// mid-stream buffering). Pausing, ending, failing, or closing the player restores normal OS
/// dimming and sleep timers.
pub(crate) fn should_keep_awake(player_open: bool, state: &PlaybackState) -> bool {
    player_open && matches!(state, PlaybackState::Playing | PlaybackState::Loading)
}

/// Tracks the last wake-lock state applied to the operating system.
#[derive(Debug, Default)]
pub(crate) struct KeepAwakePolicy {
    active: bool,
}

impl KeepAwakePolicy {
    /// Returns `Some(wanted)` when the desired state differs from what was last applied.
    pub(crate) fn change_for(&self, player_open: bool, state: &PlaybackState) -> Option<bool> {
        let wanted = should_keep_awake(player_open, state);
        (wanted != self.active).then_some(wanted)
    }

    /// Records that `active` has been dispatched to the OS wake-lock switch.
    pub(crate) fn applied(&mut self, active: bool) {
        self.active = active;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn should_keep_awake_only_when_player_open_and_playing_or_loading() {
        assert!(should_keep_awake(true, &PlaybackState::Loading));
        assert!(should_keep_awake(true, &PlaybackState::Playing));
        assert!(!should_keep_awake(true, &PlaybackState::Paused));
        assert!(!should_keep_awake(true, &PlaybackState::Idle));
        assert!(!should_keep_awake(true, &PlaybackState::Ended));
        assert!(!should_keep_awake(
            true,
            &PlaybackState::Failed("network".to_owned())
        ));
    }

    #[test]
    fn should_keep_awake_is_always_false_when_player_closed() {
        assert!(!should_keep_awake(false, &PlaybackState::Playing));
        assert!(!should_keep_awake(false, &PlaybackState::Loading));
        assert!(!should_keep_awake(false, &PlaybackState::Paused));
        assert!(!should_keep_awake(false, &PlaybackState::Idle));
    }

    #[test]
    fn policy_emits_changes_only_on_transitions() {
        let mut policy = KeepAwakePolicy::default();
        assert_eq!(policy.change_for(false, &PlaybackState::Idle), None);
        assert_eq!(policy.change_for(true, &PlaybackState::Paused), None);

        assert_eq!(
            policy.change_for(true, &PlaybackState::Loading),
            Some(true),
            "loading activates keep-awake"
        );
        policy.applied(true);
        assert_eq!(
            policy.change_for(true, &PlaybackState::Playing),
            None,
            "transition from Loading to Playing stays active"
        );

        assert_eq!(
            policy.change_for(true, &PlaybackState::Paused),
            Some(false),
            "pausing releases keep-awake"
        );
        policy.applied(false);
        assert_eq!(policy.change_for(true, &PlaybackState::Paused), None);

        assert_eq!(
            policy.change_for(true, &PlaybackState::Playing),
            Some(true),
            "resuming re-activates keep-awake"
        );
        policy.applied(true);
        assert_eq!(
            policy.change_for(false, &PlaybackState::Playing),
            Some(false),
            "closing the player releases keep-awake"
        );
    }
}
