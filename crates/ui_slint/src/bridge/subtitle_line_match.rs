//! "Match a line": the viewer presses it when someone starts to speak, the video stops, and the
//! subtitle's lines come up around that moment; the line they choose is then shown at that time.
//!
//! As in the official app, which stops the video when its delay dialog opens. Only for subtitles
//! the app keeps as files: the lines inside a stream are known only once they are played.

use std::path::PathBuf;

use player_api::{PlaybackState, SubtitleDelay};
use slint::{ComponentHandle, Model, ModelRc, VecModel};
use subtitle_store::{read_subtitle_lines, SubtitleLine};

use crate::background_work::spawn_work;
use crate::request_tickets::RequestKind;
use crate::seek_bar::format_time;
use crate::ui_events::UiEvent;
use crate::{CloudStream, SubtitleLineItem, SubtitleTiming};

use super::bridge_context::BridgeContext;
use super::player_callbacks::report;
use super::player_feedback::show_feedback;
use super::subtitle_timing::{present_delay, set_delay};

/// The pop-up when the file holds nothing to choose from.
const NO_LINES_TEXT: &str = "This subtitle has no lines to choose from";

/// The most lines listed; more than any film says.
const MAX_LISTED_LINES: usize = 20_000;

/// A line being chosen: from the press on the button until a pick or a cancel.
pub(crate) struct LineMatch {
    /// The lines in time order; empty while the file is read.
    lines: Vec<SubtitleLine>,
    /// Whether the video ran, and goes on afterwards.
    was_playing: bool,
}

pub(crate) fn wire_line_match(ctx: &BridgeContext, ui: &CloudStream) {
    let timing = ui.global::<SubtitleTiming>();
    let c = ctx.clone();
    timing.on_match_line(move || begin(&c));
    let c = ctx.clone();
    timing.on_choose_line(move |index| choose(&c, index));
    let c = ctx.clone();
    timing.on_cancel_match(move || end(&c));
}

/// Shows whether lines can be chosen, and which one the video is at while they are.
pub(crate) fn sync_line_match(ctx: &BridgeContext, ui: &CloudStream) {
    let timing = ui.global::<SubtitleTiming>();
    timing.set_can_match(shown_file(ctx).is_some());
    let at = {
        let session = ctx.session.borrow();
        let lines = session.line_match.as_ref().map(|choosing| &choosing.lines);
        lines
            .filter(|lines| !lines.is_empty())
            .map(|lines| line_at(lines, position_in_file(ctx)))
    };
    match at {
        Some(index) => timing.set_line_now(i32::try_from(index).unwrap_or(0)),
        // Also when the video was closed or replaced while its lines were shown.
        None if timing.get_lines().row_count() > 0 => timing.set_lines(ModelRc::default()),
        None => {}
    }
}

/// The file of the subtitle that shows; only one the app itself saved is ever read.
pub(crate) fn shown_file(ctx: &BridgeContext) -> Option<PathBuf> {
    let file = ctx.services.playback.as_ref()?.shown_subtitle_file()?;
    let session = ctx.session.borrow();
    let mut saved = session.ready_subtitles.iter();
    saved
        .any(|ready| ready.url == file.url)
        .then(|| PathBuf::from(file.url))
}

/// Where the video is by the subtitle file's own times.
fn position_in_file(ctx: &BridgeContext) -> i64 {
    let playback = ctx.services.playback.as_ref();
    let position_ms = playback.map_or(0, |playback| playback.status().position_ms);
    position_ms.saturating_sub(present_delay(ctx).ms())
}

/// The last line that started by `file_ms`, or the first line before that.
fn line_at(lines: &[SubtitleLine], file_ms: i64) -> usize {
    lines
        .partition_point(|line| line.start_ms <= file_ms)
        .saturating_sub(1)
}

fn begin(ctx: &BridgeContext) {
    let (Some(playback), Some(path)) = (&ctx.services.playback, shown_file(ctx)) else {
        return;
    };
    if ctx.session.borrow().line_match.is_some() {
        return;
    }
    let was_playing = playback.status().state == PlaybackState::Playing;
    if was_playing {
        report("pause", playback.set_paused(true));
    }
    ctx.session.borrow_mut().line_match = Some(LineMatch {
        lines: Vec::new(),
        was_playing,
    });
    let ticket = ctx.issue_ticket(RequestKind::SubtitleLines);
    let sender = ctx.sender();
    spawn_work("subtitle-lines", move || {
        let mut lines = read_subtitle_lines(&path).unwrap_or_else(|error| {
            tracing::warn!(%error, "the subtitle's lines could not be read");
            Vec::new()
        });
        lines.truncate(MAX_LISTED_LINES);
        sender.send(UiEvent::SubtitleLinesRead(ticket, lines));
    });
}

/// The lines arrived: shows them around the moment the video stopped at.
pub(crate) fn show_lines(ctx: &BridgeContext, ui: &CloudStream, lines: Vec<SubtitleLine>) {
    if lines.is_empty() {
        end(ctx);
        show_feedback(ui, "subtitles", NO_LINES_TEXT.to_owned(), None);
        return;
    }
    let delay = present_delay(ctx);
    let shown: Vec<SubtitleLineItem> = lines
        .iter()
        .map(|line| SubtitleLineItem {
            time: format_time(line.start_ms.saturating_add(delay.ms()).max(0)).into(),
            text: line.text.clone().into(),
        })
        .collect();
    if let Some(choosing) = ctx.session.borrow_mut().line_match.as_mut() {
        choosing.lines = lines;
    }
    sync_line_match(ctx, ui);
    let model = ModelRc::new(VecModel::from(shown));
    ui.global::<SubtitleTiming>().set_lines(model);
}

/// Shows line `index` at the moment the video is at.
fn choose(ctx: &BridgeContext, index: i32) {
    let start_ms = {
        let session = ctx.session.borrow();
        let choosing = session.line_match.as_ref();
        usize::try_from(index)
            .ok()
            .and_then(|index| choosing?.lines.get(index))
            .map(|line| line.start_ms)
    };
    if let (Some(start_ms), Some(playback)) = (start_ms, &ctx.services.playback) {
        let position_ms = playback.status().position_ms;
        set_delay(ctx, SubtitleDelay::matching(start_ms, position_ms));
    }
    end(ctx);
}

/// Puts the lines away and lets the video go on if it ran before.
fn end(ctx: &BridgeContext) {
    let choosing = ctx.session.borrow_mut().forget_line_match();
    if let (Some(choosing), Some(playback)) = (choosing, &ctx.services.playback) {
        if choosing.was_playing {
            report("pause", playback.set_paused(false));
        }
    }
    if let Some(ui) = ctx.window() {
        sync_line_match(ctx, &ui);
    }
}

#[cfg(test)]
#[path = "subtitle_line_match_window_tests.rs"]
mod tests;
