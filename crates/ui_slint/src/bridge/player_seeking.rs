//! Jumps in the video: a click on the bar goes at once, the arrow keys and ±10 s are spaced out
//! ([`crate::seek_scheduler`]) and the bar holds the jump target while the player catches up. On a
//! source that can't skip ahead a jump goes only inside what is downloaded; further, the viewer is
//! told and nothing is sent (mpv would read everything up to it).

use std::time::Instant;

use app_services::PlaybackService;

use crate::feedback_text::{seek_text, CANT_SKIP_AHEAD_TEXT};
use crate::from_start_plan::seek_allowed;
use crate::live_playback::relative_seek_target;
use crate::seek_bar::format_time;
use crate::CloudStream;

use super::bridge_context::BridgeContext;
use super::player_callbacks::report;
use super::player_feedback::show_feedback;

pub(crate) fn wire_seeking(ctx: &BridgeContext, ui: &CloudStream) {
    let c = ctx.clone();
    ui.on_seek_to(move |ms| jump_to(&c, ms as i64));
    let c = ctx.clone();
    ui.on_seek_by(move |delta| seek_by(&c, delta as i64));
}

/// A click or drag on the bar: goes at once, holds the target briefly, and forgets queued keys.
fn jump_to(ctx: &BridgeContext, target_ms: i64) {
    let Some(playback) = &ctx.services.playback else {
        return;
    };
    if !may_jump(ctx, playback, target_ms) {
        return;
    }
    if !ctx.session.borrow_mut().interruption.move_to(target_ms) {
        ctx.session
            .borrow_mut()
            .seeks
            .send_now(target_ms, Instant::now());
        report("seek", playback.seek_to(target_ms));
    }
    if let Some(ui) = ctx.window() {
        show_position(&ui, target_ms);
        show_feedback(
            &ui,
            "jump",
            format!("Jump to {}", format_time(target_ms)),
            None,
        );
    }
}

/// An arrow key or ±10 s: counted from where the last jump goes, sent now or a moment later.
fn seek_by(ctx: &BridgeContext, delta_ms: i64) {
    let Some(playback) = &ctx.services.playback else {
        return;
    };
    let now = Instant::now();
    let told = playback.tick();
    let (status, base, is_live) = {
        let session = ctx.session.borrow();
        let status = session.interruption.shown(told);
        let is_live = session
            .target
            .as_ref()
            .is_some_and(|item| item.kind.is_live());
        let base = session.seeks.seek_base(status.position_ms, now);
        (status, base, is_live)
    };
    let Some(target) = relative_seek_target(base, delta_ms, status.duration_ms, is_live) else {
        return;
    };
    if !may_jump(ctx, playback, target) {
        return;
    }
    if !ctx.session.borrow_mut().interruption.move_to(target) {
        let send = ctx.session.borrow_mut().seeks.press(target, now);
        if let Some(target) = send {
            report("seek", playback.seek_to(target));
        }
    }
    if let Some(ui) = ctx.window() {
        show_position(&ui, target);
        let icon = if delta_ms < 0 { "back" } else { "forward" };
        show_feedback(&ui, icon, seek_text(delta_ms), None);
    }
}

/// Whether a jump to `target_ms` may be sent; when it may not (a source that can't skip ahead and
/// a target outside what is downloaded), the viewer is told why.
pub(crate) fn may_jump(ctx: &BridgeContext, playback: &PlaybackService, target_ms: i64) -> bool {
    let seek = {
        let session = ctx.session.borrow();
        session.seek_of(session.selected)
    };
    if seek.is_seekable() {
        return true;
    }
    let allowed = seek_allowed(seek, target_ms, &playback.status().downloaded);
    if !allowed {
        tracing::debug!(
            target_ms,
            "jump refused: the source can't skip ahead that far"
        );
        if let Some(ui) = ctx.window() {
            show_feedback(&ui, "source", CANT_SKIP_AHEAD_TEXT.to_owned(), None);
        }
    }
    allowed
}

/// Sends the waiting key jump once its time has come (called by the frame timer).
pub(crate) fn send_due_seek(ctx: &BridgeContext) {
    let due = ctx.session.borrow_mut().seeks.due(Instant::now());
    if let (Some(target), Some(playback)) = (due, &ctx.services.playback) {
        report("seek", playback.seek_to(target));
    }
}

/// Where the bar and the time say the video is: the jump's target while settling, else `playing_ms`.
pub(crate) fn shown_position(ctx: &BridgeContext, playing_ms: i64) -> i64 {
    ctx.session
        .borrow_mut()
        .seeks
        .shown_position(playing_ms, Instant::now())
}

fn show_position(ui: &CloudStream, position_ms: i64) {
    ui.set_position_ms(position_ms as f32);
    ui.set_position_text(format_time(position_ms).into());
}
