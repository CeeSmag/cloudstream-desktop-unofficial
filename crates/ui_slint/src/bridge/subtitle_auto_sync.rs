//! "Automatic sync": the video stops, the film is listened to in the background, the subtitles are
//! moved when the answer is certain, and the video goes on if it ran before.
//!
//! The listening and the decision are in `app_services` (`sync_subtitles`); here is the button.
//! Like "Match a line" it is for subtitles the app keeps as files.

use std::sync::Arc;

use app_services::{SyncOutcome, SyncStage};
use player_api::PlaybackState;
use slint::ComponentHandle;

use crate::background_work::spawn_work;
use crate::request_tickets::RequestKind;
use crate::subtitle_sync_text::{outcome_text, stage_text, INSIDE_VIDEO_TEXT};
use crate::ui_events::UiEvent;
use crate::{CloudStream, SubtitleTiming};

use super::bridge_context::BridgeContext;
use super::player_callbacks::report;
use super::subtitle_line_match::shown_file;
use super::subtitle_timing::sync_subtitle_timing;

/// What the panel says after a sync, and whether that is a refusal.
pub(crate) type Note = Option<(&'static str, bool)>;

/// What the Timing panel says about the automatic sync.
#[derive(Default)]
pub(crate) struct AutoSync {
    /// While one runs.
    running: Option<Running>,
    /// How the last one ended, until something else happens to the subtitles.
    note: Note,
}

impl AutoSync {
    pub(crate) fn end(&mut self, note: Note) -> Option<Running> {
        self.note = note;
        self.running.take()
    }

    /// The subtitles were moved by hand, or changed: what the last sync said is over.
    pub(crate) fn forget_note(&mut self) {
        self.note = None;
    }
}

/// A sync that runs.
pub(crate) struct Running {
    stage: SyncStage,
    /// Whether the video ran, and goes on afterwards.
    was_playing: bool,
}

pub(crate) fn wire_auto_sync(ctx: &BridgeContext, ui: &CloudStream) {
    let timing = ui.global::<SubtitleTiming>();
    let c = ctx.clone();
    timing.on_sync(move || begin(&c));
    let c = ctx.clone();
    timing.on_cancel_sync(move || cancel(&c));
}

/// Shows whether a sync runs or can run, and what became of the last one.
pub(crate) fn show_auto_sync(ctx: &BridgeContext, ui: &CloudStream) {
    let can_sync = shown_file(ctx).is_some();
    let session = ctx.session.borrow();
    let AutoSync { running, note } = &session.auto_sync;
    let (text, is_refusal) = match running {
        Some(running) => (stage_text(running.stage), false),
        None if !can_sync => (INSIDE_VIDEO_TEXT, false),
        None => note.unwrap_or_default(),
    };
    let timing = ui.global::<SubtitleTiming>();
    timing.set_can_sync(can_sync);
    timing.set_syncing(running.is_some());
    timing.set_sync_text(text.into());
    timing.set_sync_refused(is_refusal);
}

fn begin(ctx: &BridgeContext) {
    let (Some(playback), Some(file)) = (&ctx.services.playback, shown_file(ctx)) else {
        return;
    };
    {
        let session = ctx.session.borrow();
        if session.auto_sync.running.is_some() || session.line_match.is_some() {
            return;
        }
    }
    let was_playing = playback.status().state == PlaybackState::Playing;
    if was_playing {
        report("pause", playback.set_paused(true));
    }
    ctx.session.borrow_mut().auto_sync = AutoSync {
        running: Some(Running {
            stage: SyncStage::Listening,
            was_playing,
        }),
        note: None,
    };
    refresh(ctx);
    let ticket = ctx.issue_ticket(RequestKind::SubtitleSync);
    let sync = playback.begin_subtitle_sync();
    let (playback, sender) = (Arc::clone(playback), ctx.sender());
    spawn_work("subtitle-sync", move || {
        let on_stage = |stage| sender.send(UiEvent::SubtitleSyncStage(ticket, stage));
        let outcome = playback.sync_subtitles(sync, &file, &on_stage);
        sender.send(UiEvent::SubtitleSyncEnded(ticket, outcome));
    });
}

pub(crate) fn show_stage(ctx: &BridgeContext, stage: SyncStage) {
    if let Some(running) = &mut ctx.session.borrow_mut().auto_sync.running {
        running.stage = stage;
    }
    refresh(ctx);
}

/// The sync ended by itself: says how, and lets the video go on if it ran before.
pub(crate) fn show_outcome(ctx: &BridgeContext, outcome: SyncOutcome) {
    end(ctx, outcome_text(outcome));
}

/// The viewer had enough of it, or left the panel; the subtitles stay as they are.
fn cancel(ctx: &BridgeContext) {
    if let Some(playback) = &ctx.services.playback {
        playback.stop_subtitle_sync();
    }
    end(ctx, None);
}

fn end(ctx: &BridgeContext, note: Note) {
    let ended = ctx.session.borrow_mut().forget_auto_sync(note);
    if let (Some(ended), Some(playback)) = (ended, &ctx.services.playback) {
        if ended.was_playing {
            report("pause", playback.set_paused(false));
        }
    }
    refresh(ctx);
}

fn refresh(ctx: &BridgeContext) {
    if let Some(ui) = ctx.window() {
        sync_subtitle_timing(ctx, &ui);
    }
}

#[cfg(test)]
#[path = "subtitle_auto_sync_window_tests.rs"]
mod tests;
