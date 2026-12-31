//! Asks before switching to a source that can't skip ahead while the video is past the point it can
//! catch up to: switching would start the video over (the owner's rule: ask, never silently lose
//! the place). The fallback after a failure cannot ask and only tells (`switch_to`).
//!
//! The question belongs to the video it was asked for: an answer that arrives after another video
//! was opened (or its sources were refreshed) is dropped.

use slint::ComponentHandle;

use crate::from_start_plan::needs_start_over_confirm;
use crate::request_tickets::Ticket;
use crate::{CloudStream, StartOverConfirm};

use super::bridge_context::BridgeContext;
use super::source_flaws::place_in_title;
use super::stream_opening::switch_source;

/// The source the viewer picked, for the video the question was asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct PendingStartOver {
    pub(crate) ticket: Ticket,
    pub(crate) index: usize,
}

pub(crate) fn wire_start_over_confirm(ctx: &BridgeContext, ui: &CloudStream) {
    let c = ctx.clone();
    ui.global::<StartOverConfirm>()
        .on_start_over(move || start_over(&c));
    let c = ctx.clone();
    ui.global::<StartOverConfirm>()
        .on_cancel(move || forget_start_over(&c));
}

/// The viewer picked source `index` in the Sources menu: switch, or first ask to start over.
pub(crate) fn pick_source(ctx: &BridgeContext, index: usize) {
    let Some(ui) = ctx.window() else {
        return;
    };
    let (seek, ticket) = {
        let session = ctx.session.borrow();
        (session.seek_of(index), session.open_ticket)
    };
    let position = place_in_title(ctx, &ui);
    match ticket.filter(|_| needs_start_over_confirm(seek, position)) {
        Some(ticket) => {
            tracing::debug!(
                index,
                position,
                "asking to start over on a source that can't skip ahead"
            );
            ctx.session.borrow_mut().start_over = Some(PendingStartOver { ticket, index });
            ui.global::<StartOverConfirm>().set_shown(true);
        }
        None => {
            forget_start_over(ctx);
            switch_source(ctx, index);
        }
    }
}

/// Start over: switches, if the question is still about the video on screen.
fn start_over(ctx: &BridgeContext) {
    let pending = ctx.session.borrow_mut().start_over.take();
    hide(ctx);
    let current = ctx.session.borrow().open_ticket;
    match pending {
        Some(pending) if Some(pending.ticket) == current => {
            tracing::debug!(index = pending.index, "the viewer chose to start over");
            switch_source(ctx, pending.index);
        }
        Some(pending) => {
            tracing::debug!(
                index = pending.index,
                "start over for a video no longer open; dropped"
            );
        }
        None => {}
    }
}

/// Drops the question (Cancel, the Sources panel closed, another source picked, a new video).
pub(crate) fn forget_start_over(ctx: &BridgeContext) {
    ctx.session.borrow_mut().start_over = None;
    hide(ctx);
}

fn hide(ctx: &BridgeContext) {
    if let Some(ui) = ctx.window() {
        ui.global::<StartOverConfirm>().set_shown(false);
    }
}

#[cfg(test)]
#[path = "start_over_confirm_window_tests.rs"]
mod window_tests;
