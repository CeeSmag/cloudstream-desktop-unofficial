//! Carries out what `interruption` decides when the connection of a film or episode is lost: keeps
//! the player open at the place, asks the video's sources in the background whether they answer
//! again, opens the stream once more, and shows the viewer what happens.
//!
//! A live channel, a trailer and a video that is not the title are left alone: they end as ever.
//! Every other start or stop of a stream ends the interruption (`Session::forget_interruption`). An
//! answer that comes later finds nobody waiting; one that comes during a newer interruption is
//! dropped by its ticket.

use std::sync::Arc;
use std::time::Instant;

use app_services::{has_ended_early, WrongLength};
use playback_session::{ask_again, SourcesAnswer, SourcesToAsk};
use player_api::{PlaybackState, PlaybackStatus};
use slint::ComponentHandle;

use crate::background_work::spawn_work;
use crate::from_start_plan::StartPlan;
use crate::interruption::{Card, Next, Stop};
use crate::playback_watch::usable_sources;
use crate::request_tickets::RequestKind;
use crate::seek_bar::format_time;
use crate::ui_events::UiEvent;
use crate::{CloudStream, StreamInterruption};

use super::bridge_context::BridgeContext;
use super::playback_reactions::{fallback_to_source, react_to_status};
use super::player_callbacks::report;
use super::seek_source_preference::allows_from_start;
use super::session::Session;
use super::stream_opening::play_stream;

pub(crate) fn wire_stream_recovery(ctx: &BridgeContext, ui: &CloudStream) {
    let c = ctx.clone();
    ui.global::<StreamInterruption>()
        .on_try_again(move || try_again(&c));
}

/// The player's status as the screen shows it, with the card that explains it.
pub(crate) fn show_interruption(
    ctx: &BridgeContext,
    ui: &CloudStream,
    told: &PlaybackStatus,
) -> PlaybackStatus {
    let session = ctx.session.borrow();
    let card = session.interruption.card(told);
    let global = ui.global::<StreamInterruption>();
    global.set_shown(card.is_some());
    global.set_given_up(card == Some(Card::GivenUp));
    let place_ms = session.interruption.place_ms().unwrap_or_default();
    global.set_place(format_time(place_ms).into());
    global.set_has_others(session.links.len() > 1);
    session.interruption.shown(told.clone())
}

/// The player closes.
pub(crate) fn hide_interruption(ui: &CloudStream) {
    ui.global::<StreamInterruption>().set_shown(false);
}

/// Looks at what the player says about the stream. Returns whether an interruption takes care of
/// it; else a stop is an end or a failure like any other.
pub(crate) fn follow_interruption(
    ctx: &BridgeContext,
    ui: &CloudStream,
    told: &PlaybackStatus,
) -> bool {
    let now = Instant::now();
    if hears_of_a_stop(&ctx.session.borrow(), told) {
        let stop = ctx.session.borrow_mut().interruption.stopped(now, told);
        match stop {
            Stop::Interrupted => tracing::info!(
                position_ms = told.position_ms,
                length_ms = told.duration_ms,
                "the video was interrupted; trying to go on"
            ),
            Stop::Again => tracing::debug!("the video stopped again"),
            Stop::Over => {
                tracing::info!("the source always stops at the same place: that is its end");
                end_short_source(ctx, ui, told);
                return true;
            }
        }
    }
    let took = ctx.session.borrow_mut().interruption.goes_on(now, told);
    if let Some(took) = took {
        tracing::info!(after_ms = took.as_millis() as u64, "the video goes on");
    }
    if ctx.session.borrow_mut().interruption.is_due(now) {
        ask_sources(ctx);
    }
    ctx.session.borrow().interruption.is_running()
}

/// Reacts like at any other end or failure, and says why a video is over that has more to come.
fn end_short_source(ctx: &BridgeContext, ui: &CloudStream, told: &PlaybackStatus) {
    react_to_status(ctx, ui, &told.state);
    if told.state == PlaybackState::Ended {
        let place = format_time(told.position_ms);
        let notice = format!("This source stops at {place}, before the end. Try another one.");
        ui.set_notice(notice.into());
    }
}

/// Whether the stream stopped just now, for a reason that is not its end.
fn hears_of_a_stop(session: &Session, told: &PlaybackStatus) -> bool {
    let has_stopped = matches!(told.state, PlaybackState::Ended | PlaybackState::Failed(_));
    if !has_stopped || !session.interruption.hears_stops() {
        return false;
    }
    let is_title = session
        .target
        .as_ref()
        .is_some_and(|item| item.kind.keeps_progress());
    let is_another_video = session.flaws.wrong_length() == Some(WrongLength::TooShort);
    let is_interrupted = is_title && !is_another_video && has_ended_early(told);
    session.interruption.is_running() || is_interrupted
}

/// Asks the hosts of the video's sources, off the UI thread.
fn ask_sources(ctx: &BridgeContext) {
    let allow_from_start = allows_from_start(ctx);
    let (sources, ticket, waiting) = {
        let mut session = ctx.session.borrow_mut();
        let Some(playing) = session.links.get(session.selected).cloned() else {
            let nobody = SourcesAnswer::NoneWorks;
            session.interruption.answered(Instant::now(), &nobody);
            return;
        };
        let others = usable_sources(&session.source_checks, session.selected, allow_from_start)
            .into_iter()
            .take(session.watch.fallbacks_left())
            .filter_map(|index| session.links.get(index).cloned())
            .collect();
        let ticket = session.tickets.issue(RequestKind::AskSources);
        let waiting = Arc::new(());
        session.asking_sources = Some(Arc::clone(&waiting));
        let sources = SourcesToAsk { playing, others };
        (sources, ticket, Arc::downgrade(&waiting))
    };
    let services = ctx.owned_services();
    let sender = ctx.sender();
    spawn_work("ask-sources", move || {
        let is_wanted = || waiting.strong_count() > 0;
        let answer = ask_again(&services.streams, sources, &is_wanted);
        sender.send(UiEvent::SourcesAsked(ticket, answer));
    });
}

/// The hosts were asked: goes on with the same stream or another one, or waits for the next try.
pub(crate) fn take_sources_answer(ctx: &BridgeContext, ui: &CloudStream, answer: &SourcesAnswer) {
    let next = {
        let mut session = ctx.session.borrow_mut();
        session.interruption.answered(Instant::now(), answer)
    };
    match next {
        Next::Reopen => reopen(ctx),
        Next::Another(url) => play_another(ctx, ui, &url),
        Next::Wait => {}
        Next::GiveUp => tracing::info!("the video cannot be reached; leaving it to the viewer"),
    }
}

/// Opens the stream that broke off once more where it stopped. One that can't skip ahead is read up
/// to there, however long that takes: starting over would lose the place.
fn reopen(ctx: &BridgeContext) {
    let (index, place_ms) = {
        let session = ctx.session.borrow();
        (session.selected, session.interruption.place_ms())
    };
    let plan = StartPlan::At(place_ms.unwrap_or_default());
    // When it does not start, the player still says that it stopped, which is the next try.
    if let Err(error) = play_stream(ctx, index, plan, true) {
        tracing::debug!(%error, "the stream could not be opened again");
    }
}

fn play_another(ctx: &BridgeContext, ui: &CloudStream, url: &str) {
    let (index, is_paused) = {
        let session = ctx.session.borrow();
        let index = session.links.iter().position(|link| link.url == url);
        (index, session.interruption.is_paused())
    };
    // The list may have changed since the hosts were asked.
    let Some(index) = index else {
        return;
    };
    ctx.session.borrow_mut().watch.note_fallback();
    fallback_to_source(ctx, ui, index);
    if let (Some(playback), true) = (&ctx.services.playback, is_paused) {
        report("pause", playback.set_paused(true));
    }
}

fn try_again(ctx: &BridgeContext) {
    let tries = {
        let mut session = ctx.session.borrow_mut();
        session.interruption.try_again(Instant::now())
    };
    if tries {
        tracing::info!("the viewer tries again to reach the video");
    }
}

/// Pause / play while the stream is away: the stream comes back paused or playing. Once the app
/// gave up it means "try again". Returns whether it was away, and what the viewer wants then.
pub(crate) fn pause_while_away(ctx: &BridgeContext) -> Option<bool> {
    let mut session = ctx.session.borrow_mut();
    if session.interruption.try_again(Instant::now()) {
        return Some(session.interruption.is_paused());
    }
    session.interruption.toggle_pause()
}

#[cfg(test)]
#[path = "stream_recovery_window_tests.rs"]
mod tests;
