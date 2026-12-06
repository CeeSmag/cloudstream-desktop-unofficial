//! Loads a title page in the background.

use crate::background_work::spawn_work;
use crate::request_tickets::RequestKind;
use crate::ui_events::UiEvent;
use crate::PosterItem;

use super::bridge_context::BridgeContext;
use super::details_lifecycle::{prepare_details_load, reset_details_ui, teardown_details};
use super::details_page::details_page;
use super::focus_navigation::{focus_details_start, restore_focus};
use super::session::DetailsTarget;
use super::viewport_hydration::{on_details_closed, on_details_opened};

/// Opens the title page of `item`.
pub(crate) fn load_details(ctx: &BridgeContext, item: &PosterItem) {
    let target = DetailsTarget {
        provider: item.provider.to_string(),
        url: item.url.to_string(),
        data: item.url.to_string(),
        media_key: item.media_key.to_string(),
        poster_url: Some(item.poster.to_string()).filter(|poster| !poster.is_empty()),
        ..DetailsTarget::default()
    };
    prepare_details_load(ctx, target.clone());
    let ticket = ctx.issue_ticket(RequestKind::Details);
    let fallback_title = item.title.to_string();
    show_details_pending(ctx, &fallback_title, "");
    let services = ctx.owned_services();
    let sender = ctx.sender();
    spawn_work("details", move || {
        match services.catalog.details(&target.provider, &target.url) {
            Ok(details) => {
                let page = details_page(&services, target, details, fallback_title);
                sender.send(UiEvent::DetailsLoaded(ticket, Box::new(page)));
            }
            Err(error) => {
                tracing::warn!(provider = %target.provider, %error, "title page failed to load");
                sender.send(UiEvent::DetailsFailed(ticket, error.to_string()));
            }
        }
    });
}

/// Shows the title page at once, empty, with a spinner and `status` ("" = "Loading details…").
pub(crate) fn show_details_pending(ctx: &BridgeContext, title: &str, status: &str) {
    let Some(ui) = ctx.window() else {
        return;
    };
    let was_closed = ui.get_details_title().is_empty();
    reset_details_ui(&ui);
    ui.set_details_title(title.into());
    if was_closed {
        on_details_opened(ctx, &ui);
    }
    ui.set_details_plot(status.into());
    ui.set_details_loading(true);
    focus_details_start(ctx, &ui);
}

/// Closes the pending title page, drops all Details state, and says why it could not be shown.
pub(crate) fn show_details_failed(ctx: &BridgeContext, message: &str) {
    let Some(ui) = ctx.window() else {
        return;
    };
    teardown_details(ctx, &ui);
    ui.set_notice(message.into());
    restore_focus(ctx, &ui);
    on_details_closed(ctx, &ui);
}
