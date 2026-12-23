//! The offer to switch when this PC cannot keep up with the source that plays. The viewer
//! decides: nothing is switched by itself.

use player_api::PlayerNotice;
use slint::ComponentHandle;

use crate::feedback_text::notice_feedback;
use crate::smoother_source::smoother_source;
use crate::{CloudStream, SmootherSource};

use super::bridge_context::BridgeContext;
use super::player_feedback::show_feedback;
use super::stream_opening::switch_source;

/// Connects the button of the offer.
pub(crate) fn wire_smoother_switch(ctx: &BridgeContext, ui: &CloudStream) {
    let c = ctx.clone();
    ui.global::<SmootherSource>().on_switch(move || {
        // Looked up again: the list may have changed since the offer was made.
        let easier = easier_source(&c);
        if let Some(ui) = c.window() {
            withdraw_offer(&ui);
        }
        if let Some(index) = easier {
            tracing::info!(index, "the viewer switches to a smoother source");
            switch_source(&c, index);
        }
    });
}

/// The PC does not keep up: offers an easier source, or says so when there is none.
pub(crate) fn offer_smoother_source(ctx: &BridgeContext, ui: &CloudStream) {
    // A window nobody sees shows no pictures, which looks like not keeping up.
    if ui.window().is_minimized() {
        return;
    }
    if easier_source(ctx).is_some() {
        ui.global::<SmootherSource>().set_offered(true);
    } else {
        let (icon, text) = notice_feedback(&PlayerNotice::CannotKeepUp);
        show_feedback(ui, icon, text, None);
    }
}

/// Another stream plays, or none: the offer was about the one before.
pub(crate) fn withdraw_offer(ui: &CloudStream) {
    ui.global::<SmootherSource>().set_offered(false);
}

fn easier_source(ctx: &BridgeContext) -> Option<usize> {
    let session = ctx.session.borrow();
    smoother_source(&session.sources_seen().links, session.selected)
}

#[cfg(test)]
#[path = "smoother_switch_window_tests.rs"]
mod tests;
