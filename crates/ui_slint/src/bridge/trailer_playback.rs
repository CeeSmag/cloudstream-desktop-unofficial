//! Plays the open title's trailer (the title page's Trailer button).
//!
//! The trailer opens like any video, through the same open ticket and events, so the player, its
//! Sources menu and closing behave the same. Its streams come from the trailer service (the
//! extractors) instead of the provider's link search, and it is a `PlaybackKind::Trailer`: no
//! progress, no resume point, no skip-time lookup, and no claim on the saved sources of titles.

use app_services::{PlaybackItem, PlaybackKind, UiServices};
use core_model::Trailer;
use playback_session::CheckedOpen;
use slint::ComponentHandle;

use crate::background_work::{spawn_work, UiSender};
use crate::request_tickets::Ticket;
use crate::ui_events::UiEvent;
use crate::{CloudStream, TitlePageExtras};

use super::bridge_context::BridgeContext;
use super::stream_opening::{open_session_ui, ready_player};

pub(crate) fn wire_trailer(ctx: &BridgeContext, ui: &CloudStream) {
    let c = ctx.clone();
    ui.global::<TitlePageExtras>()
        .on_play_trailer(move || play_trailer(&c));
}

/// Offers the Trailer button when the page's title has trailers.
pub(crate) fn show_trailer_button(ui: &CloudStream, trailers: &[Trailer]) {
    ui.global::<TitlePageExtras>()
        .set_has_trailer(!trailers.is_empty());
}

/// The item a trailer of the open title plays as: under the title's provider and page, never
/// remembered.
pub(crate) fn trailer_item(provider: &str, detail_url: &str, trailer: &Trailer) -> PlaybackItem {
    PlaybackItem {
        provider: provider.to_owned(),
        media_key: format!("trailer:{}", trailer.extractor_url),
        title: String::new(),
        detail_url: detail_url.to_owned(),
        poster_url: None,
        season: None,
        episode: None,
        next_episode: None,
        kind: PlaybackKind::Trailer,
    }
}

fn play_trailer(ctx: &BridgeContext) {
    let (provider, url, trailers) = {
        let session = ctx.session.borrow();
        (
            session.details.provider.clone(),
            session.details.url.clone(),
            session.details.extras.trailers.clone(),
        )
    };
    let Some(first) = trailers.first() else {
        return;
    };
    if !ready_player(ctx) {
        return;
    }
    let title = ctx
        .window()
        .map(|ui| ui.get_details_title().to_string())
        .unwrap_or_default();
    let item = PlaybackItem {
        title: title.clone(),
        ..trailer_item(&provider, &url, first)
    };
    tracing::debug!(%provider, trailers = trailers.len(), "trailer requested");
    // Leaving the trailer must not save its streams as the sources of the last opened title.
    ctx.session.borrow_mut().kept_sources = None;
    let (_, _, ticket) = open_session_ui(
        ctx,
        &item,
        &first.extractor_url,
        &format!("{title} — Trailer"),
    );
    let services = ctx.owned_services();
    let sender = ctx.sender();
    spawn_work("open-trailer", move || {
        find_and_announce(&services, &trailers, ticket, &sender);
    });
}

/// Finds the trailer's streams and reports them through the open events of `ticket`.
fn find_and_announce(
    services: &UiServices,
    trailers: &[Trailer],
    ticket: Ticket,
    sender: &UiSender,
) {
    match services.trailers.first_playable(trailers) {
        Ok(found) => {
            let opened = CheckedOpen {
                links: found.links.into_iter().map(|link| (link, None)).collect(),
                play_index: Some(0),
                subtitles: found.subtitles,
            };
            sender.send(UiEvent::OpenUpdate(ticket, opened));
            sender.send(UiEvent::OpenReady(ticket, 0));
        }
        Err(error) => {
            tracing::info!(%error, "no trailer could be opened");
            sender.send(UiEvent::OpenFailed(ticket, error.to_string()));
        }
    }
    sender.send(UiEvent::OpenFinished(ticket));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trailer_item_is_never_remembered_and_names_its_trailer() {
        let trailer = Trailer {
            extractor_url: "https://yt.test/abc".to_owned(),
            ..Trailer::default()
        };
        let item = trailer_item("SampleCine", "https://samplecine.test/show", &trailer);
        assert_eq!(item.kind, PlaybackKind::Trailer);
        assert!(!item.kind.keeps_progress());
        assert_eq!(item.media_key, "trailer:https://yt.test/abc");
        assert_eq!(item.detail_url, "https://samplecine.test/show");
        assert!(item.next_episode.is_none());
    }
}
