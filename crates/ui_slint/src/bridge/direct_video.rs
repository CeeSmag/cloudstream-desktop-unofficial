//! Direct video: the player presents on a surface of its own that Windows shows behind the
//! window. The window only has to stop drawing its background there; no picture passes through it.
//!
//! The player makes its surface in the background, so the frame timer looks for it. Whatever goes
//! wrong ends in the way video was drawn before (`gl_video.rs`), with the video going on.

use std::cell::Cell;
use std::sync::atomic::Ordering;

use player_api::{DirectVideoTarget, PlayerSurface};
use slint::ComponentHandle;

use crate::background_work::spawn_work;
use crate::{CloudStream, DirectVideo};

use super::app_window::app_window;
use super::bridge_context::BridgeContext;
use super::player_polling::follow_window_size;

/// Whether the player's surface is behind the window right now.
#[derive(Default)]
pub(crate) struct DirectVideoState {
    is_shown: Cell<bool>,
    /// How many times larger than it was drawn the surface is shown.
    enlargement: Cell<f32>,
    /// Direct video was turned on once: it stays off when a player gave it up since then.
    was_offered: Cell<bool>,
}

/// Turns direct video on when the window, which draws now, lets what is behind it through.
pub(crate) fn enable_direct_video(ctx: &BridgeContext) {
    let extras = ctx.extras.borrow();
    let is_usable = extras.video_host.as_ref().is_some_and(|h| h.is_usable());
    if !is_usable {
        ctx.services.direct_video.store(false, Ordering::SeqCst);
    } else if !ctx.direct.was_offered.replace(true) {
        ctx.services.direct_video.store(true, Ordering::SeqCst);
        tracing::info!("the window is composed over the video: direct video is available");
    }
}

/// Puts the player's surface behind the window once there is one, and keeps it the window's size.
pub(crate) fn show_direct_video(
    ctx: &BridgeContext,
    ui: &CloudStream,
    target: &dyn DirectVideoTarget,
) {
    if ctx.direct.is_shown.get() {
        follow_window_size(ctx, ui);
        follow_enlargement(ctx, target);
        return;
    }
    let Some(surface) = target.surface() else {
        return;
    };
    follow_window_size(ctx, ui);
    let window = app_window(ui);
    show_surface(ctx, ui, target, (window, &surface));
}

/// Shows `surface` behind `window`; when that fails the player moves to another output.
fn show_surface(
    ctx: &BridgeContext,
    ui: &CloudStream,
    target: &dyn DirectVideoTarget,
    (window, surface): (Option<isize>, &PlayerSurface),
) {
    match put_behind_window(ctx, window, surface) {
        Ok(()) => {
            ctx.direct.is_shown.set(true);
            ctx.direct.enlargement.set(1.0);
            ui.global::<DirectVideo>().set_shown(true);
        }
        Err(reason) => target.give_up(&reason),
    }
}

/// A graphics card that is too slow draws smaller pictures; Windows then enlarges them.
fn follow_enlargement(ctx: &BridgeContext, target: &dyn DirectVideoTarget) {
    let wanted = target.enlargement();
    if ctx.direct.enlargement.replace(wanted) == wanted {
        return;
    }
    if let Some(host) = ctx.extras.borrow().video_host.as_ref() {
        host.enlarge(wanted);
    }
}

fn put_behind_window(
    ctx: &BridgeContext,
    window: Option<isize>,
    surface: &PlayerSurface,
) -> Result<(), String> {
    let window = window.ok_or("the window has no handle")?;
    let extras = ctx.extras.borrow();
    let host = extras.video_host.as_ref().ok_or("nothing to show it")?;
    host.show(window, surface)
        .map_err(|error| error.to_string())
}

/// Takes the player's surface away and lets the window draw its background again.
pub(crate) fn hide_direct_video(ctx: &BridgeContext, ui: &CloudStream) {
    if !ctx.direct.is_shown.replace(false) {
        return;
    }
    ui.global::<DirectVideo>().set_shown(false);
    if let Some(host) = ctx.extras.borrow().video_host.as_ref() {
        host.hide();
    }
}

/// Starts the player in the background while the sources of a video are still looked for, so
/// the video need not wait for it.
pub(crate) fn prepare_player(ctx: &BridgeContext) {
    if let Some(playback) = ctx.services.playback.clone() {
        playback.expect_play();
        spawn_work("prepare-player", move || playback.prepare());
    }
}

#[cfg(test)]
#[path = "direct_video_window_tests.rs"]
mod tests;
