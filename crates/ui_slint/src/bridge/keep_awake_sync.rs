//! Keeps the OS display/system wake lock in step with video playback state.

use player_api::PlaybackState;

use super::bridge_context::BridgeContext;

/// Updates the OS wake-lock switch whenever `(player_open, state)` changes the wanted state.
pub(crate) fn sync_keep_awake(ctx: &BridgeContext, player_open: bool, state: &PlaybackState) {
    let change = ctx
        .session
        .borrow()
        .keep_awake
        .change_for(player_open, state);
    let Some(active) = change else {
        return;
    };
    ctx.session.borrow_mut().keep_awake.applied(active);
    if let Some(switch) = ctx.extras.borrow().keep_awake.as_ref() {
        switch(active);
    }
    tracing::debug!(
        active,
        player_open,
        ?state,
        "display keep-awake state changed"
    );
}

/// Immediately releases the OS wake lock (called on player exit, closed-player ticks, and app exit).
pub(crate) fn release_keep_awake(ctx: &BridgeContext) {
    sync_keep_awake(ctx, false, &PlaybackState::Idle);
}

#[cfg(test)]
#[path = "keep_awake_sync_window_tests.rs"]
mod window_tests;
