//! Builds the window, wires it, loads the plugins and runs the event loop.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use app_services::UiServices;
use slint::{ComponentHandle, ModelRc, VecModel};

use crate::background_work::EventPump;
use crate::cloudflare_prompts::PromptQueue;
use crate::posters::{empty_episodes, empty_posters, empty_shelves};
use crate::{BackgroundWork, CloudStream};

use super::app_extras::AppExtras;
use super::asset_delivery::PictureDeliveryBatch;
use super::asset_placeholders::PlaceholderStore;
use super::asset_store::{pool_bytes, SharedAssetStore};
use super::bridge_context::BridgeContext;
use super::callback_wiring::wire_callbacks;
use super::cloudflare_drain::drain_cloudflare;
use super::cursor_sync::sync_cursor;
use super::debug_logging::apply_saved_debug_logging;
use super::event_dispatch::drain_events;
use super::focus_screens::follow_window_width;
use super::gl_video::{install as install_gl_video, GlVideoState};
use super::initial_settings::apply_settings_to_ui;
use super::keep_awake_sync::release_keep_awake;
use super::player_exit::{tick_playback_helper_parker, tick_playback_plugin_parker};
use super::player_polling::{poll_player, show_latest_frame};
use super::plugin_startup::{start_extensions, stop_waiting_when_late};
use super::session::Session;

/// How often the UI thread reads the player's status, and picks up background results whose wake
/// did not reach it.
const UI_TICK: Duration = Duration::from_millis(200);
/// How often a new video frame is looked for (60 per second).
const FRAME_TICK: Duration = Duration::from_millis(16);

/// Runs the desktop app until its window closes, with Cloudflare / data-dir handles from the shell.
pub fn run_desktop_app_with(services: UiServices, extras: AppExtras) -> Result<(), String> {
    let ui = CloudStream::new().map_err(|error| error.to_string())?;
    // Flags first: Segoe UI Emoji, appended next, would draw the flag letters as plain letters.
    crate::flag_font::register_flag_font();
    crate::windows_fonts::register_windows_fallback_fonts();
    let pool = picture_pool_bytes(&services);
    let ctx = BridgeContext {
        ui: ui.as_weak(),
        services: Rc::new(services),
        session: Rc::new(RefCell::new(Session::default())),
        pump: Rc::new(waking_pump(&ui)),
        extras: Rc::new(RefCell::new(extras)),
        prompts: Rc::new(RefCell::new(PromptQueue::default())),
        images: SharedAssetStore::new(pool),
        picture_batch: PictureDeliveryBatch::default(),
        placeholders: PlaceholderStore::default(),
        picture_pool_bytes: pool,
        gl: Rc::new(GlVideoState::default()),
        direct: Rc::default(),
    };
    let results_ctx = ctx.clone();
    ui.global::<BackgroundWork>().on_results_ready(move || {
        if let Some(ui) = results_ctx.window() {
            drain_events(&results_ctx, &ui);
            drain_cloudflare(&results_ctx, &ui);
        }
    });
    wake_on_checks(&ctx);
    install_gl_video(&ctx, &ui);
    set_empty_models(&ui);
    apply_settings_to_ui(&ui, &ctx.services);
    wire_callbacks(&ctx, &ui);
    apply_saved_debug_logging(&ctx, &ui);
    start_extensions(&ctx);
    super::webview_dialog::start_webview_probe(&ctx);
    let frames = Rc::new(slint::Timer::default());
    let timer = slint::Timer::default();
    let tick_ctx = ctx.clone();
    let tick_frames = Rc::clone(&frames);
    timer.start(slint::TimerMode::Repeated, UI_TICK, move || {
        ui_tick(&tick_ctx);
        if let Some(ui) = tick_ctx.window() {
            follow_player(&tick_ctx, &tick_frames, ui.get_player_open());
        }
    });
    ui.run().map_err(|error| error.to_string())?;
    release_keep_awake(&ctx);
    if let Some(playback) = ctx.services.playback.as_ref() {
        playback.flush_progress();
    }
    ctx.session.borrow().repository_discovery.stop();
    drop(frames);
    drop(timer);
    Ok(())
}

/// News about a site's check reaches the UI at once instead of at its next tick.
fn wake_on_checks(ctx: &BridgeContext) {
    if let Some(watch) = ctx.extras.borrow().cloudflare.as_ref() {
        let sender = ctx.sender();
        watch.wake_with(move || sender.wake());
    }
}

/// Looks for video frames only while the player is open: 60 wake-ups a second are not free.
fn follow_player(ctx: &BridgeContext, frames: &slint::Timer, is_open: bool) {
    if is_open == frames.running() {
        return;
    }
    if !is_open {
        frames.stop();
        return;
    }
    let ctx = ctx.clone();
    frames.start(slint::TimerMode::Repeated, FRAME_TICK, move || {
        if let Some(ui) = ctx.window() {
            show_latest_frame(&ctx, &ui);
        }
    });
}

/// The channel for background results, each of which wakes the UI thread.
fn waking_pump(ui: &CloudStream) -> EventPump {
    let weak = ui.as_weak();
    EventPump::new(move || {
        weak.upgrade_in_event_loop(|ui| {
            ui.global::<BackgroundWork>().invoke_results_ready();
        })
        .is_ok()
    })
}

/// The pool of pictures kept after they leave the screen, from the PC tier. When the settings
/// cannot be read the pool is empty: the lowest memory, at the cost of reloading on return.
fn picture_pool_bytes(services: &UiServices) -> usize {
    match services.settings.performance_budget() {
        Ok(budget) => pool_bytes(budget.image_pool_mib),
        Err(error) => {
            tracing::warn!(%error, "performance settings unreadable; keeping no picture pool");
            0
        }
    }
}

/// One UI tick: background results, the player's status, the pointer, Cloudflare prompts.
fn ui_tick(ctx: &BridgeContext) {
    let Some(ui) = ctx.window() else {
        return;
    };
    drain_events(ctx, &ui);
    poll_player(ctx, &ui);
    if !ui.get_player_open() {
        release_keep_awake(ctx);
    }
    tick_playback_plugin_parker(ctx, &ui);
    tick_playback_helper_parker(ctx, &ui);
    sync_cursor(ctx, &ui);
    drain_cloudflare(ctx, &ui);
    follow_window_width(&ui);
    stop_waiting_when_late(ctx, &ui, Instant::now());
}

fn set_empty_models(ui: &CloudStream) {
    ui.set_home_shelves(empty_shelves());
    ui.set_search_items(empty_posters());
    ui.set_browse_items(empty_posters());
    ui.set_library_items(empty_posters());
    ui.set_continue_items(empty_posters());
    ui.set_episodes(empty_episodes());
    ui.set_sources(ModelRc::new(
        VecModel::from(Vec::<crate::SourceItem>::new()),
    ));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bridge::test_bridge::TestBridge;

    #[test]
    fn follow_player_looks_for_frames_only_while_the_player_is_open() {
        let bridge = TestBridge::new("frame_timer");
        let frames = slint::Timer::default();
        let running = |is_open| {
            follow_player(&bridge.ctx, &frames, is_open);
            frames.running()
        };
        assert!(!running(false));
        assert!(running(true));
        assert!(running(true));
        assert!(!running(false));
    }
}
