//! The title page's trailers, as the official TV page offers them.
//!
//! When a page opens, its trailers are looked for in the background (the official
//! `loadTrailers`: the first three, extracted at once). The Trailer button shows only when that
//! found streams (`resultPlayTrailer.isGone = extractedTrailerLinks.isEmpty()`), and pressing it
//! plays them at once, without subtitles. Settings > Preferences > "Trailers" (the official
//! `show_trailers_key`, on by default) turns all of it off.
//!
//! The trailer opens like any video, through the same open ticket and events, so the player, its
//! Sources menu and closing behave the same. It is a `PlaybackKind::Trailer`: no progress, no
//! resume point, no skip-time lookup, and no claim on the saved sources of titles. The lookup
//! answers under a `Trailers` ticket, so a page closed or replaced meanwhile never shows them.

use app_services::{PlaybackItem, PlaybackKind};
use core_model::{PlayableLink, Trailer};
use playback_session::CheckedOpen;
use slint::ComponentHandle;

use crate::background_work::spawn_work;
use crate::request_tickets::RequestKind;
use crate::ui_events::UiEvent;
use crate::{CloudStream, TitlePageExtras, TrailerPreference};

use super::bridge_context::BridgeContext;
use super::stream_opening::{open_session_ui, ready_player};

pub(crate) fn wire_trailer(ctx: &BridgeContext, ui: &CloudStream) {
    let c = ctx.clone();
    ui.global::<TitlePageExtras>()
        .on_play_trailer(move || play_trailer(&c));
    let c = ctx.clone();
    ui.global::<TrailerPreference>()
        .on_changed(move |enabled| set_trailers_enabled(&c, enabled));
    let enabled = ctx.services.settings.show_trailers().unwrap_or(true);
    ui.global::<TrailerPreference>().set_enabled(enabled);
}

fn set_trailers_enabled(ctx: &BridgeContext, enabled: bool) {
    if let Err(error) = ctx.services.settings.set_show_trailers(enabled) {
        tracing::warn!(%error, "could not save the trailers setting");
    }
    if let Some(ui) = ctx.window() {
        ui.global::<TrailerPreference>().set_enabled(enabled);
        if !enabled {
            forget_trailers(ctx, &ui);
        }
    }
}

/// Starts looking for the trailers of the page just shown; the button stays hidden until
/// streams are found.
pub(crate) fn look_for_trailers(ctx: &BridgeContext, ui: &CloudStream, trailers: &[Trailer]) {
    forget_trailers(ctx, ui);
    if trailers.is_empty() || !ctx.services.settings.show_trailers().unwrap_or(true) {
        return;
    }
    let ticket = ctx.issue_ticket(RequestKind::Trailers);
    let trailers = trailers.to_vec();
    let services = ctx.owned_services();
    let sender = ctx.sender();
    tracing::debug!(
        trailers = trailers.len(),
        "looking for the title's trailers"
    );
    spawn_work("find-trailers", move || {
        let streams = services.trailers.streams(&trailers);
        sender.send(UiEvent::TrailersFound(ticket, streams));
    });
}

/// The page's trailer streams came back: keep them and offer the button when there are any.
pub(crate) fn show_found_trailers(
    ctx: &BridgeContext,
    ui: &CloudStream,
    streams: Vec<PlayableLink>,
) {
    tracing::debug!(streams = streams.len(), "trailer streams for the page");
    ui.global::<TitlePageExtras>()
        .set_has_trailer(!streams.is_empty());
    ctx.session.borrow_mut().details.trailer_streams = streams;
}

/// No trailers on the page any more (another page, the page closed, trailers switched off): a
/// lookup still running is dropped when it answers.
pub(crate) fn forget_trailers(ctx: &BridgeContext, ui: &CloudStream) {
    ui.global::<TitlePageExtras>().set_has_trailer(false);
    let mut session = ctx.session.borrow_mut();
    session.tickets.cancel(RequestKind::Trailers);
    session.details.trailer_streams.clear();
}

/// The item a trailer of the open title plays as: under the title's provider and page, never
/// remembered.
pub(crate) fn trailer_item(provider: &str, detail_url: &str, first: &PlayableLink) -> PlaybackItem {
    PlaybackItem {
        provider: provider.to_owned(),
        media_key: format!("trailer:{}", first.url),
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
    let (provider, url, streams) = {
        let session = ctx.session.borrow();
        (
            session.details.provider.clone(),
            session.details.url.clone(),
            session.details.trailer_streams.clone(),
        )
    };
    let Some(first) = streams.first() else {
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
    tracing::debug!(%provider, streams = streams.len(), "trailer played");
    // Leaving the trailer must not save its streams as the sources of the last opened title.
    ctx.session.borrow_mut().kept_sources = None;
    let (_, _, ticket) = open_session_ui(ctx, &item, &first.url, &format!("{title} — Trailer"));
    let opened = CheckedOpen {
        links: streams.into_iter().map(|link| (link, None)).collect(),
        play_index: Some(0),
        // The official trailer player gets no subtitles.
        subtitles: Vec::new(),
    };
    let sender = ctx.sender();
    sender.send(UiEvent::OpenUpdate(ticket, opened));
    sender.send(UiEvent::OpenReady(ticket, 0));
    sender.send(UiEvent::OpenFinished(ticket));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trailer_item_is_never_remembered_and_names_its_stream() {
        let first = PlayableLink {
            url: "https://v.test/trailer.mp4".to_owned(),
            ..PlayableLink::default()
        };
        let item = trailer_item("SampleCine", "https://samplecine.test/show", &first);
        assert_eq!(item.kind, PlaybackKind::Trailer);
        assert!(!item.kind.keeps_progress());
        assert_eq!(item.media_key, "trailer:https://v.test/trailer.mp4");
        assert_eq!(item.detail_url, "https://samplecine.test/show");
        assert!(item.next_episode.is_none());
    }
}
