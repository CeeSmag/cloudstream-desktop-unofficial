//! Unified Layer 4 (Video Player) exit: immediate RAM, `libmpv`, and disk-cache teardown.
//!
//! Leaving the player (Back, stream ended, or fatal playback failure) immediately stops playback,
//! releases frame buffers, GL textures, the local stream proxy, all per-video `Session` and Slint
//! UI state, schedules immediate GL detach + background `libmpv` teardown, and purges Layer 4
//! disk caches (`sources/` and `subtitles/`). User SQLite state (watch progress, resume pointers)
//! is never touched. Intra-player transitions (next/previous episode, source switch, channel zap)
//! stay inside Layer 4 and cancel any pending release so continuous watching stays warm.

use std::sync::Arc;
use std::time::Instant;

use slint::{ComponentHandle, ModelRc};

use crate::background_work::spawn_work;
use crate::playback_plugin_parker::HELPER_PARK_GRACE;
use crate::{CloudStream, SourceMenuInfo, StartOverConfirm};

use super::bridge_context::BridgeContext;
use super::direct_video::hide_direct_video;
use super::keep_awake_sync::release_keep_awake;
use super::layer_lifecycle::on_layer4_exit;
use super::player_callbacks::report;
use super::player_polling::{clear_video_frame, reset_tracks_ui};
use super::smoother_switch::withdraw_offer;
use super::stream_recovery::hide_interruption;
use super::subtitle_timing::sync_subtitle_timing;
use super::watched_state::reload_watched_state;
use super::webview_dialog::maybe_prompt_at_home;

/// Stops playback, drops all per-video UI and session state, detaches GL and releases `libmpv`
/// immediately on a background thread, and purges Layer 4 disk caches (`sources/`, `subtitles/`).
pub(crate) fn exit_player(ctx: &BridgeContext, ui: &CloudStream, reason: Option<String>) {
    let release_token = {
        let mut session = ctx.session.borrow_mut();
        session.abandon_open();
        session.playback_plugin_parker.cancel();
        session.playback_helper_parker.cancel();
        session.player_release.begin_release()
    };
    leave_playback_cloudflare_quiet(ctx);
    log_interface_pauses(ctx);
    let keeps_progress = keeps_progress(ctx);
    let source_clear = ctx.services.title_cache.begin_clear();
    let subtitle_clear = ctx.services.subtitles.begin_clear();
    release_keep_awake(ctx);
    hide_direct_video(ctx, ui);
    if let Some(playback) = &ctx.services.playback {
        report("stop", playback.stop());
    }
    ctx.session.borrow_mut().clear_playback_state();
    reset_player_ui(ctx, ui);
    ctx.gl.request_release_target();
    release_player_now(ctx, ui, release_token);
    purge_player_caches(ctx, source_clear, subtitle_clear);
    ui.window().request_redraw();
    on_layer4_exit(ctx, ui);
    if keeps_progress {
        reload_watched_state(ctx); // after the stop above, which stored the last place
    }
    maybe_prompt_at_home(ctx, ui);
    if let Some(reason) = reason {
        tracing::warn!(%reason, "playback gave up");
        ui.set_notice(reason.into());
    }
}

/// Whether the open video leaves a place to go on from (a trailer or a live channel does not).
fn keeps_progress(ctx: &BridgeContext) -> bool {
    let session = ctx.session.borrow();
    let item = session.target.as_ref();
    item.is_some_and(|item| item.kind.keeps_progress())
}

/// Writes how often the interface stood still while the player was open.
fn log_interface_pauses(ctx: &BridgeContext) {
    let summary = ctx.session.borrow_mut().interface_pauses.take_summary();
    if let Some(summary) = summary {
        tracing::info!(
            noticeable = summary.noticeable,
            longest_ms = summary.longest.as_millis() as u64,
            "interface pauses while the player was open"
        );
    }
}

/// Cancels any pending `libmpv` release, playback plugin park, or GL detach when a new video opens.
pub(crate) fn cancel_player_release(ctx: &BridgeContext) {
    let mut session = ctx.session.borrow_mut();
    session.player_release.cancel();
    session.playback_plugin_parker.cancel();
    session.playback_helper_parker.cancel();
    drop(session);
    leave_playback_cloudflare_quiet(ctx);
    ctx.gl.cancel_detach();
}

/// Enters Cloudflare Playback Quiet Mode (saved passes stay active, hidden background resolves/checks
/// pause) and arms the 5 s timer to stop `cloudstream-verify` once idle.
pub(crate) fn enter_playback_cloudflare_quiet(ctx: &BridgeContext) {
    if let Some(watch) = ctx.extras.borrow().cloudflare.as_ref() {
        watch.set_playback_quiet(true);
    }
    ctx.session
        .borrow_mut()
        .playback_helper_parker
        .arm_for(Instant::now(), HELPER_PARK_GRACE);
}

/// Leaves Cloudflare Playback Quiet Mode and disarms any pending helper park timer.
pub(crate) fn leave_playback_cloudflare_quiet(ctx: &BridgeContext) {
    ctx.session.borrow_mut().playback_helper_parker.cancel();
    if let Some(watch) = ctx.extras.borrow().cloudflare.as_ref() {
        watch.set_playback_quiet(false);
    }
}

/// Checks the 5-second Layer 4 helper park timer and asks the Cloudflare watcher to stop
/// `cloudstream-verify` once no interactive check or resolve remains.
pub(crate) fn tick_playback_helper_parker(ctx: &BridgeContext, ui: &CloudStream) {
    if !ui.get_player_open() {
        return;
    }
    let due = {
        let mut session = ctx.session.borrow_mut();
        if session.sources_refreshing {
            false
        } else {
            session.playback_helper_parker.take_due(Instant::now())
        }
    };
    if due {
        if let Some(watch) = ctx.extras.borrow().cloudflare.as_ref() {
            watch.park_helper_if_idle();
        }
    }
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

/// The video that was being opened never came: lets go of the player started ahead of it.
pub(crate) fn release_unused_player(ctx: &BridgeContext, ui: &CloudStream) {
    if ui.get_player_open() {
        return;
    }
    let token = ctx.session.borrow_mut().player_release.begin_release();
    release_player_now(ctx, ui, token);
}

/// Detaches any GL render context on the rendering thread first, then releases `DeferredPlayer`
/// on a background thread so `mpv_terminate_destroy` never blocks the UI thread.
fn release_player_now(ctx: &BridgeContext, ui: &CloudStream, token: u64) {
    let Some(playback) = ctx.services.playback.clone() else {
        return;
    };
    let session = std::rc::Rc::clone(&ctx.session);
    let on_detached = Box::new(move || {
        if !session.borrow().player_release.is_current(token) {
            tracing::debug!(token, "stale player teardown cancelled by new playback");
            return;
        }
        tracing::info!(token, "tearing down libmpv immediately on Layer 4 exit");
        let playback = Arc::clone(&playback);
        spawn_work("release-player", move || playback.release());
    });
    let needs_gl_frame = ctx.gl.is_attached();
    ctx.gl.request_detach(on_detached);
    if needs_gl_frame {
        ui.window().request_redraw();
    }
}

/// Purges Layer 4 disk caches (`sources/` and `subtitles/`) off the UI thread using the
/// generation tokens claimed synchronously during `exit_player`.
fn purge_player_caches(ctx: &BridgeContext, source_clear: u64, subtitle_clear: u64) {
    let title_cache = Arc::clone(&ctx.services.title_cache);
    let subtitles = Arc::clone(&ctx.services.subtitles);
    spawn_work("purge-player-caches", move || {
        let sources_removed = title_cache.finish_clear(source_clear);
        let subtitles_removed = subtitles.finish_clear(subtitle_clear);
        tracing::debug!(
            sources_removed,
            subtitles_removed,
            "finished Layer 4 disk cache purge"
        );
    });
}

fn reset_player_ui(ctx: &BridgeContext, ui: &CloudStream) {
    clear_video_frame(ctx, ui);
    withdraw_offer(ui);
    hide_interruption(ui);
    reset_tracks_ui(ctx, ui);
    sync_subtitle_timing(ctx, ui);
    reset_player_opening_ui(ui);
    reset_player_timeline_ui(ui);
    ui.set_player_title("".into());
    ui.set_player_waiting("".into());
    ui.set_player_audio_only(false);
    ui.set_player_feedback("".into());
    ui.set_player_feedback_icon("".into());
    ui.set_player_feedback_level(-1.0);
    ui.set_player_live(false);
    ui.set_paused(false);
    ui.global::<StartOverConfirm>().set_shown(false);
    ui.set_player_open_panel(0);
    ui.set_player_open(false);
}

fn reset_player_opening_ui(ui: &CloudStream) {
    ui.set_open_busy(false);
    ui.set_open_status("".into());
    ui.set_open_title("".into());
    ui.set_open_fraction(0.0);
    ui.set_can_skip_checks(false);
    ui.set_sources(ModelRc::default());
    ui.set_source_info(SourceMenuInfo::default());
    ui.set_show_sources(false);
    ui.set_sources_loading(false);
    ui.set_sources_status("".into());
    ui.set_focus_sources(false);
    ui.set_subtitles_loading(false);
    ui.set_subtitles_status("".into());
    ui.set_focus_subtitles(false);
}

fn reset_player_timeline_ui(ui: &CloudStream) {
    ui.set_position_ms(0.0);
    ui.set_duration_ms(1.0);
    ui.set_position_text("0:00".into());
    ui.set_duration_text("0:00".into());
    ui.set_buffered_fraction(0.0);
    ui.set_chapter_notches(ModelRc::default());
    ui.set_skip_marks(ModelRc::default());
    ui.set_skip_label("".into());
    ui.set_skip_key("".into());
    ui.set_has_next_episode(false);
    ui.set_has_previous_episode(false);
}

#[cfg(test)]
#[path = "player_exit_tests.rs"]
mod tests;
