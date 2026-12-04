//! Window-level integration tests verifying that OS keep-awake follows real playback polling,
//! pausing, buffering, player exit, and closed-player UI ticks without duplicate OS calls.

use std::sync::{Arc, Mutex};

use player_api::{PlaybackRequest, PlaybackState, PlaybackStatus, PlayerError, VideoPlayer};

use crate::bridge::player_exit::exit_player;
use crate::bridge::player_polling::poll_player;
use crate::bridge::test_bridge::TestBridge;

use super::release_keep_awake;

struct ScriptedPlayer {
    status: Mutex<PlaybackStatus>,
}

impl ScriptedPlayer {
    fn new(state: PlaybackState) -> Self {
        Self {
            status: Mutex::new(PlaybackStatus {
                state,
                has_video: true,
                ..PlaybackStatus::default()
            }),
        }
    }

    fn set_state(&self, state: PlaybackState, is_buffering: bool) {
        let mut status = self.status.lock().expect("status");
        status.state = state;
        status.is_buffering = is_buffering;
    }
}

impl VideoPlayer for ScriptedPlayer {
    fn play(&self, _: &PlaybackRequest) -> Result<(), PlayerError> {
        Ok(())
    }

    fn set_paused(&self, paused: bool) -> Result<(), PlayerError> {
        self.set_state(
            if paused {
                PlaybackState::Paused
            } else {
                PlaybackState::Playing
            },
            false,
        );
        Ok(())
    }

    fn seek_to(&self, _: i64) -> Result<(), PlayerError> {
        Ok(())
    }

    fn stop(&self) -> Result<(), PlayerError> {
        self.set_state(PlaybackState::Idle, false);
        Ok(())
    }

    fn status(&self) -> PlaybackStatus {
        self.status.lock().expect("status").clone()
    }
}

fn attach_recorder(bridge: &TestBridge) -> Arc<Mutex<Vec<bool>>> {
    let transitions = Arc::new(Mutex::new(Vec::new()));
    let recorded = Arc::clone(&transitions);
    bridge.ctx.extras.borrow_mut().keep_awake = Some(Box::new(move |active| {
        recorded.lock().expect("recorded").push(active);
    }));
    transitions
}

#[test]
fn poll_player_and_exit_toggle_keep_awake_only_on_state_transitions() {
    let player = Arc::new(ScriptedPlayer::new(PlaybackState::Loading));
    let bridge = TestBridge::with_player("keep_awake_lifecycle", player.clone());
    let transitions = attach_recorder(&bridge);

    // Player closed: polling does not activate keep-awake.
    bridge.ui.set_player_open(false);
    poll_player(&bridge.ctx, &bridge.ui);
    assert!(transitions.lock().expect("transitions").is_empty());

    // Open player while Loading -> Playing -> Playing (buffering): activates once, no duplicates.
    bridge.ui.set_player_open(true);
    poll_player(&bridge.ctx, &bridge.ui);
    player.set_state(PlaybackState::Playing, false);
    poll_player(&bridge.ctx, &bridge.ui);
    player.set_state(PlaybackState::Playing, true);
    poll_player(&bridge.ctx, &bridge.ui);
    assert_eq!(*transitions.lock().expect("transitions"), vec![true]);

    // Pause releases immediately; repeated ticks while paused do not re-emit.
    player.set_state(PlaybackState::Paused, false);
    poll_player(&bridge.ctx, &bridge.ui);
    poll_player(&bridge.ctx, &bridge.ui);
    assert_eq!(*transitions.lock().expect("transitions"), vec![true, false]);

    // Resume re-activates keep-awake.
    player.set_state(PlaybackState::Playing, false);
    poll_player(&bridge.ctx, &bridge.ui);
    assert_eq!(
        *transitions.lock().expect("transitions"),
        vec![true, false, true]
    );

    // Exiting the player releases keep-awake immediately without waiting for another tick.
    exit_player(&bridge.ctx, &bridge.ui, None);
    assert_eq!(
        *transitions.lock().expect("transitions"),
        vec![true, false, true, false]
    );
}

#[test]
fn release_keep_awake_clears_active_lock_when_player_closes_externally() {
    let player = Arc::new(ScriptedPlayer::new(PlaybackState::Playing));
    let bridge = TestBridge::with_player("keep_awake_external_close", player);
    let transitions = attach_recorder(&bridge);

    bridge.ui.set_player_open(true);
    poll_player(&bridge.ctx, &bridge.ui);
    assert_eq!(*transitions.lock().expect("transitions"), vec![true]);

    release_keep_awake(&bridge.ctx);
    release_keep_awake(&bridge.ctx);
    assert_eq!(*transitions.lock().expect("transitions"), vec![true, false]);
}
