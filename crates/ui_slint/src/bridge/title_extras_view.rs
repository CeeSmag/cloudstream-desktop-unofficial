//! The provider's extras on the open title page: next airing, "Coming soon…", the logo and the
//! recommended titles (Slint global `TitlePageExtras`).

use poster_artwork::{ArtworkRequest, ArtworkSize};
use slint::{ComponentHandle, Model};

use crate::posters::{empty_posters, posters_from_search};
use crate::title_facts::next_airing_text;
use crate::ui_events::TitleExtras;
use crate::{CloudStream, TitlePageExtras};

use super::bridge_context::BridgeContext;
use super::details_artwork::remember_ephemeral;
use super::details_loading::load_details;
use super::home_callbacks::row;
use super::poster_hydrate::{artwork_headers, provider_referer, request_ephemeral_sized};
use super::trailer_playback::{forget_trailers, look_for_trailers};

pub(crate) fn wire_title_extras(ctx: &BridgeContext, ui: &CloudStream) {
    let c = ctx.clone();
    ui.global::<TitlePageExtras>()
        .on_open_recommendation(move |index| open_recommendation(&c, row(index)));
}

/// Shows the extras of the page that was just loaded (`Session::details`).
///
/// It reads them itself, under a borrow that ends at once: the work below borrows the session
/// mutably (`remember_ephemeral`). A caller passing `&ctx.session.borrow()...` kept its borrow
/// alive for the whole call, and every title with a logo or recommended titles crashed the app.
pub(crate) fn show_title_extras(ctx: &BridgeContext, ui: &CloudStream) {
    let extras = ctx.session.borrow().details.extras.clone();
    show_extras(ctx, ui, &extras);
}

fn show_extras(ctx: &BridgeContext, ui: &CloudStream, extras: &TitleExtras) {
    let global = ui.global::<TitlePageExtras>();
    let now_secs = ctx.services.clock.now_ms() / 1_000;
    let (what, when) = extras
        .next_airing
        .and_then(|airing| next_airing_text(&airing, now_secs))
        .unwrap_or_default();
    global.set_next_airing_what(what.into());
    global.set_next_airing_when(when.into());
    global.set_coming_soon(extras.coming_soon);
    global.set_logo(slint::Image::default());
    global.set_recommendations(posters_from_search(&extras.recommendations));
    look_for_trailers(ctx, ui, &extras.trailers);
    hydrate_logo(ctx, extras, ui.get_details_title().as_str());
    hydrate_recommendations(ctx, ui);
}

/// Re-hydrates logo and recommendation artwork for the open title page without re-running
/// trailer lookups (used when returning from fullscreen playback).
pub(crate) fn rehydrate_title_extras_artwork(ctx: &BridgeContext, ui: &CloudStream) {
    let extras = ctx.session.borrow().details.extras.clone();
    hydrate_logo(ctx, &extras, ui.get_details_title().as_str());
    hydrate_recommendations(ctx, ui);
}

/// Empties every extra (the page closed, or another title is loading).
pub(crate) fn clear_title_extras(ctx: &BridgeContext, ui: &CloudStream) {
    let global = ui.global::<TitlePageExtras>();
    global.set_next_airing_what("".into());
    global.set_next_airing_when("".into());
    global.set_coming_soon(false);
    global.set_logo(slint::Image::default());
    global.set_recommendations(empty_posters());
    forget_trailers(ctx, ui);
}

fn hydrate_logo(ctx: &BridgeContext, extras: &TitleExtras, title: &str) {
    let Some(url) = extras.logo_url.clone() else {
        return;
    };
    let provider = ctx.session.borrow().details.provider.clone();
    let referer = provider_referer(ctx, &provider);
    let headers = artwork_headers(&extras.poster_headers, referer.as_deref());
    remember_ephemeral(ctx, &url);
    // Only for the page it was asked for: the viewer may have opened another title meanwhile.
    let expected = title.to_owned();
    request_ephemeral_sized(
        ctx,
        ArtworkRequest {
            raw_url: &url,
            size: ArtworkSize::Logo,
            headers,
        },
        move |ui, image| {
            if ui.get_details_title().as_str() == expected {
                ui.global::<TitlePageExtras>().set_logo(image);
            }
        },
    );
}

/// Loads the recommended titles' posters with each one's own headers and the provider's site.
fn hydrate_recommendations(ctx: &BridgeContext, ui: &CloudStream) {
    let provider = ctx.session.borrow().details.provider.clone();
    let referer = provider_referer(ctx, &provider);
    let model = ui.global::<TitlePageExtras>().get_recommendations();
    for (index, item) in model.iter().enumerate() {
        let url = item.poster.to_string();
        if url.is_empty() {
            continue;
        }
        remember_ephemeral(ctx, &url);
        let headers = artwork_headers(
            &crate::posters::decode_poster_headers(&item.poster_headers),
            referer.as_deref(),
        );
        let expected = url.clone();
        let request = ArtworkRequest {
            raw_url: &url,
            size: ArtworkSize::Tile,
            headers,
        };
        request_ephemeral_sized(ctx, request, move |ui, image| {
            let rows = ui.global::<TitlePageExtras>().get_recommendations();
            if let Some(mut shown) = rows.row_data(index) {
                if shown.poster.as_str() == expected {
                    shown.image = image;
                    rows.set_row_data(index, shown);
                }
            }
        });
    }
}

/// Opens the recommended title at `index`, like a search result.
fn open_recommendation(ctx: &BridgeContext, index: usize) {
    let Some(ui) = ctx.window() else {
        return;
    };
    let item = ui
        .global::<TitlePageExtras>()
        .get_recommendations()
        .row_data(index);
    if let Some(item) = item {
        tracing::debug!(provider = %item.provider, "recommended title opened");
        load_details(ctx, &item);
    }
}
