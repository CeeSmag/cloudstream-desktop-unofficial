//! Unified player exit and 60-second idle player teardown.
//!
//! Leaving the player (Back, stream ended, or playback failure) immediately stops playback,
//! releases frame buffers, GL textures, the local stream proxy, and all per-video `Session` and
//! Slint UI state, then arms a 60-second idle countdown to tear down `libmpv` if the viewer stays
//! away. Autoplay next episode, source switching, and channel zapping cancel the countdown so
//! continuous watching stays instant.

use std::sync::Arc;
use std::time::Instant;

use slint::{ComponentHandle, ModelRc};

use crate::background_work::spawn_work;
use crate::CloudStream;

use super::artwork_suspend::resume_active_screen_artwork;
use super::bridge_context::BridgeContext;
use super::catalog_events::show_continue_watching;
use super::keep_awake_sync::release_keep_awake;
use super::player_callbacks::report;
use super::player_polling::{clear_video_frame, reset_tracks_ui};
use super::source_persist::persist_playing_sources;

/// Stops playback, drops all per-video UI and session state immediately, frees idle GL textures,
/// resumes active screen artwork, and arms the 60-second idle `libmpv` teardown timer.
pub(crate) fn exit_player(ctx: &BridgeContext, ui: &CloudStream, reason: Option<String>) {
    {
        let mut session = ctx.session.borrow_mut();
        session.abandon_open();
        session.playback_plugin_parker.cancel();
    }
    persist_playing_sources(ctx);
    release_keep_awake(ctx);
    if let Some(playback) = &ctx.services.playback {
        report("stop", playback.stop());
    }
    ctx.session.borrow_mut().clear_playback_state();
    reset_player_ui(ctx, ui);
    ctx.gl.request_release_target();
    ui.window().request_redraw();
    let token = ctx
        .session
        .borrow_mut()
        .idle_player_reaper
        .arm(Instant::now());
    tracing::debug!(token, "player exited; armed 60s idle libmpv teardown");
    show_continue_watching(ctx, ui);
    resume_active_screen_artwork(ctx, ui);
    if let Some(reason) = reason {
        tracing::warn!(%reason, "playback gave up");
        ui.set_notice(reason.into());
    }
}

/// Cancels any pending idle `libmpv` teardown, playback plugin park, or GL detach when a new video opens.
pub(crate) fn cancel_idle_teardown(ctx: &BridgeContext) {
    let mut session = ctx.session.borrow_mut();
    session.idle_player_reaper.cancel();
    session.playback_plugin_parker.cancel();
    drop(session);
    ctx.gl.cancel_detach();
}

/// Arms the 20-second playback grace timer to park idle plugin JVMs once playback is settled.
pub(crate) fn arm_playback_plugin_parker(ctx: &BridgeContext) {
    if ctx
        .services
        .settings
        .park_plugins_during_playback()
        .unwrap_or(true)
    {
        ctx.session
            .borrow_mut()
            .playback_plugin_parker
            .arm(Instant::now());
    }
}

/// Checks the 20-second playback-idle timer and parks idle plugin JVMs off the UI thread.
pub(crate) fn tick_playback_plugin_parker(ctx: &BridgeContext, ui: &CloudStream) {
    if !ui.get_player_open() {
        return;
    }
    let due = {
        let mut session = ctx.session.borrow_mut();
        if session.sources_loading {
            false
        } else {
            session.playback_plugin_parker.take_due(Instant::now())
        }
    };
    if !due {
        return;
    }
    if !ctx
        .services
        .settings
        .park_plugins_during_playback()
        .unwrap_or(true)
    {
        return;
    }
    let extensions = ctx.services.extensions.clone();
    spawn_work("park-idle-plugins", move || {
        let parked = extensions.park_idle_workers();
        if parked > 0 {
            tracing::info!(parked, "parked idle plugin worker(s) during playback");
        }
    });
}

/// Checks the 60-second idle timer on each UI tick and tears down `libmpv` once due.
pub(crate) fn tick_idle_player_reaper(ctx: &BridgeContext, ui: &CloudStream) {
    if ui.get_player_open() {
        return;
    }
    let due = ctx
        .session
        .borrow_mut()
        .idle_player_reaper
        .take_due(Instant::now());
    if let Some(token) = due {
        release_idle_player(ctx, ui, token);
    }
}

/// Detaches any GL render context on the rendering thread first, then releases `DeferredPlayer`
/// on a background thread so `mpv_terminate_destroy` never blocks the UI thread.
fn release_idle_player(ctx: &BridgeContext, ui: &CloudStream, token: u64) {
    let Some(playback) = ctx.services.playback.clone() else {
        return;
    };
    let session = std::rc::Rc::clone(&ctx.session);
    let on_detached = Box::new(move || {
        if !session.borrow().idle_player_reaper.is_current(token) {
            tracing::debug!(
                token,
                "stale idle player teardown cancelled by new playback"
            );
            return;
        }
        tracing::info!(token, "tearing down idle libmpv instance after 60s away");
        let playback = Arc::clone(&playback);
        spawn_work("release-player", move || playback.release());
    });
    let needs_gl_frame = ctx.gl.is_attached();
    ctx.gl.request_detach(on_detached);
    if needs_gl_frame {
        ui.window().request_redraw();
    }
}

fn reset_player_ui(ctx: &BridgeContext, ui: &CloudStream) {
    clear_video_frame(ctx, ui);
    reset_tracks_ui(ctx, ui);
    ui.set_sources(ModelRc::default());
    ui.set_show_sources(false);
    ui.set_sources_loading(false);
    ui.set_sources_status("".into());
    ui.set_subtitles_loading(false);
    ui.set_subtitles_status("".into());
    ui.set_focus_sources(false);
    ui.set_focus_subtitles(false);
    ui.set_player_open_panel(0);
    ui.set_player_open(false);
}

#[cfg(test)]
#[path = "player_exit_tests.rs"]
mod tests;
