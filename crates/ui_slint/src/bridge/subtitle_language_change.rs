//! Applies a change of the preferred subtitle languages (from Settings or the player's language
//! panel) to the video that is open right now: its subtitle downloads restart for the new
//! languages, or stop when none is left, and the viewer is told.

use std::collections::HashSet;

use playback_session::LoadFocus;
use player_api::Language;

use crate::request_tickets::Ticket;

use super::bridge_context::BridgeContext;
use super::player_feedback::show_feedback;
use super::player_polling::sync_subtitles_indicator;
use super::session::Session;
use super::source_picker::show_sources;
use super::stream_opening::start_subtitle_delivery;
use super::subtitle_delivery::SubtitleDeliveryHandle;
use super::subtitle_languages::language_change_feedback;

/// Restarts the open video's subtitle downloads for `languages` (already saved) and confirms it.
pub(crate) fn apply_subtitle_language_change(ctx: &BridgeContext, languages: &[Language]) {
    let item = ctx.session.borrow().target.clone();
    let restarted = item.is_some_and(|item| {
        let mut session = ctx.session.borrow_mut();
        let replaced = restart_delivery(&mut session, |ticket, delivered| {
            start_subtitle_delivery(ctx, &item, ticket, delivered)
        });
        // The flags of the Subtitles menu follow the new languages on the next poll.
        session.shown_tracks.clear();
        replaced.is_some()
    });
    tracing::debug!(
        languages = languages.len(),
        downloads_off = languages.is_empty(),
        restarted,
        "preferred subtitle languages changed"
    );
    let Some(ui) = ctx.window() else {
        return;
    };
    let text = language_change_feedback(languages);
    if ui.get_player_open() {
        show_feedback(&ui, "subtitles", text, None);
    } else {
        ui.set_notice(text.into());
    }
    sync_subtitles_indicator(ctx, &ui);
    show_sources(ctx);
}

/// Swaps the open video's subtitle delivery for the one `start` makes (`None` = downloads off),
/// under the open video's own ticket so its files still reach it. Returns `None` when no video is
/// open; otherwise `Some` with the replaced delivery, already stopped (`None` inside when there
/// was none). Files the old delivery has in flight are dropped by it, not delivered.
pub(crate) fn restart_delivery(
    session: &mut Session,
    start: impl FnOnce(Ticket, HashSet<String>) -> Option<SubtitleDeliveryHandle>,
) -> Option<Option<SubtitleDeliveryHandle>> {
    let ticket = session
        .open_ticket
        .filter(|ticket| session.tickets.is_current(*ticket))?;
    let old = session.subtitle_delivery.take();
    if let Some(old) = &old {
        old.stop();
    }
    let delivery = start(ticket, session.delivered_subtitle_urls.clone());
    if let Some(delivery) = &delivery {
        delivery.submit(&session.provider_subtitles);
        delivery.set_paused(session.load_focus == LoadFocus::Sources);
        if !session.sources_loading {
            // The open has ended, so every subtitle is in `provider_subtitles`: share leftovers.
            delivery.finish_discovery();
        }
    }
    session.subtitle_delivery = delivery;
    session.look_for_subtitles_again();
    Some(old)
}

#[cfg(test)]
#[path = "subtitle_language_change_tests.rs"]
mod tests;
