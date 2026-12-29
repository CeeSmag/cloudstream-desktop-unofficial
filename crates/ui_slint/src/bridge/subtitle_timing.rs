//! Moving the open video's subtitles earlier or later: the Timing panel and the keys Z and X.
//!
//! The delay itself lives in the playback service, which also decides how long it lasts; the
//! screen is only told (`sync_subtitle_timing`, after every change and on every UI tick).

use player_api::{SubtitleDelay, TrackKind};
use slint::ComponentHandle;

use crate::subtitle_timing_text::{delay_sentence, delay_text, typed_delay, NO_SUBTITLES_TEXT};
use crate::{CloudStream, SubtitleTiming};

use super::bridge_context::BridgeContext;
use super::player_callbacks::report;
use super::player_feedback::show_feedback;
use super::subtitle_auto_sync::{show_auto_sync, wire_auto_sync};
use super::subtitle_line_match::{sync_line_match, wire_line_match};

/// `PlayerOverlay.open-panel` while the Timing panel is open.
const TIMING_PANEL: i32 = 4;

pub(crate) fn wire_subtitle_timing(ctx: &BridgeContext, ui: &CloudStream) {
    let timing = ui.global::<SubtitleTiming>();
    let c = ctx.clone();
    timing.on_move(move |step_ms| move_subtitles(&c, i64::from(step_ms)));
    let c = ctx.clone();
    timing.on_typed(move |text| {
        let delay = typed_delay(&text);
        if let Some(delay) = delay {
            set_delay(&c, delay);
        }
        delay.is_some()
    });
    let c = ctx.clone();
    timing.on_reset(move || set_delay(&c, SubtitleDelay::NONE));
    wire_line_match(ctx, ui);
    wire_auto_sync(ctx, ui);
}

/// Shows the delay the subtitles have now.
pub(crate) fn sync_subtitle_timing(ctx: &BridgeContext, ui: &CloudStream) {
    let delay = present_delay(ctx);
    let timing = ui.global::<SubtitleTiming>();
    timing.set_available(is_subtitle_on(ctx));
    timing.set_moved(delay != SubtitleDelay::NONE);
    timing.set_value(delay_text(delay).into());
    timing.set_sentence(delay_sentence(delay).into());
    timing.set_ms_text(delay.ms().to_string().into());
    sync_line_match(ctx, ui);
    show_auto_sync(ctx, ui);
}

/// The delay the open video's subtitles are shown with.
pub(crate) fn present_delay(ctx: &BridgeContext) -> SubtitleDelay {
    let playback = ctx.services.playback.as_ref();
    playback.map_or(SubtitleDelay::NONE, |playback| playback.subtitle_delay())
}

fn is_subtitle_on(ctx: &BridgeContext) -> bool {
    let session = ctx.session.borrow();
    let mut tracks = session.shown_tracks.iter();
    tracks.any(|track| track.kind == TrackKind::Subtitle && track.selected)
}

fn move_subtitles(ctx: &BridgeContext, step_ms: i64) {
    let Some(playback) = &ctx.services.playback else {
        return;
    };
    // Nothing would be seen of it now, and a forgotten delay would spoil the subtitle chosen next.
    if !is_subtitle_on(ctx) {
        tell(ctx, NO_SUBTITLES_TEXT.to_owned());
        return;
    }
    let moved = playback.move_subtitles(step_ms);
    ctx.session.borrow_mut().auto_sync.forget_note();
    if let Ok(delay) = &moved {
        tell(ctx, delay_sentence(*delay));
    }
    report("subtitle delay", moved.map(drop));
}

pub(crate) fn set_delay(ctx: &BridgeContext, delay: SubtitleDelay) {
    let Some(playback) = &ctx.services.playback else {
        return;
    };
    report("subtitle delay", playback.set_subtitle_delay(delay));
    ctx.session.borrow_mut().auto_sync.forget_note();
    if let Some(ui) = ctx.window() {
        sync_subtitle_timing(ctx, &ui);
    }
}

/// Confirms a change in the pop-up, unless the panel is open and says it already.
fn tell(ctx: &BridgeContext, text: String) {
    if let Some(ui) = ctx.window() {
        sync_subtitle_timing(ctx, &ui);
        if ui.get_player_open_panel() != TIMING_PANEL {
            show_feedback(&ui, "subtitles", text, None);
        }
    }
}

#[cfg(test)]
#[path = "subtitle_timing_window_tests.rs"]
mod tests;
