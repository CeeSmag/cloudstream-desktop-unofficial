//! The provider's extras on the open title page: next airing, "Coming soon…", the logo and the
//! recommended titles (Slint global `TitlePageExtras`).

use poster_artwork::{ArtworkRequest, ArtworkSize};
use slint::{ComponentHandle, Image, Model};

use crate::posters::posters_from_search;
use crate::title_facts::next_airing_text;
use crate::ui_events::TitleExtras;
use crate::viewport_window::WindowBounds;
use crate::{CloudStream, TitlePageExtras};

use super::bridge_context::BridgeContext;
use super::details_lifecycle::details_artwork_guard;
use super::details_loading::load_details;
use super::home_callbacks::row;
use super::poster_hydrate::{artwork_headers, provider_referer, request_scoped_ephemeral};
use super::trailer_playback::look_for_trailers;

pub(crate) fn wire_title_extras(ctx: &BridgeContext, ui: &CloudStream) {
    let c = ctx.clone();
    ui.global::<TitlePageExtras>()
        .on_open_recommendation(move |index| open_recommendation(&c, row(index)));
}

/// Shows the extras of the page that was just loaded (`Session::details`).
///
/// Recommendations artwork hydration is viewport-gated by `details_viewport_hydration`.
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
    global.set_logo(Image::default());
    global.set_recommendations(posters_from_search(&extras.recommendations));
    look_for_trailers(ctx, ui, &extras.trailers);
    hydrate_logo(ctx, extras);
}

/// Re-hydrates the title logo without re-running trailer lookups (used when returning from
/// fullscreen playback; recommendations follow `sync_details_viewport`).
pub(crate) fn rehydrate_title_extras_logo(ctx: &BridgeContext) {
    let extras = ctx.session.borrow().details.extras.clone();
    hydrate_logo(ctx, &extras);
}

fn hydrate_logo(ctx: &BridgeContext, extras: &TitleExtras) {
    let Some(url) = extras.logo_url.clone() else {
        return;
    };
    let provider = ctx.session.borrow().details.provider.clone();
    let referer = provider_referer(ctx, &provider);
    let headers = artwork_headers(&extras.poster_headers, referer.as_deref());
    let guard = details_artwork_guard(ctx);
    request_scoped_ephemeral(
        ctx,
        ArtworkRequest {
            raw_url: &url,
            size: ArtworkSize::Logo,
            headers,
        },
        guard,
        move |ui, image| {
            ui.global::<TitlePageExtras>().set_logo(image);
        },
    );
}

/// Evicts recommendation posters outside `bounds.keep_range()` and hydrates missing tiles inside
/// `bounds.hydrate_range()`.
pub(crate) fn hydrate_recommendations_in_window(
    ctx: &BridgeContext,
    ui: &CloudStream,
    bounds: WindowBounds,
) {
    let model = ui.global::<TitlePageExtras>().get_recommendations();
    evict_recommendations_outside(&model, bounds);
    let provider = ctx.session.borrow().details.provider.clone();
    let referer = provider_referer(ctx, &provider);
    let guard = details_artwork_guard(ctx);
    for index in bounds.hydrate_range() {
        let Some(item) = model.row_data(index) else {
            continue;
        };
        let url = item.poster.to_string();
        if url.is_empty() || item.image.size().width > 0 {
            continue;
        }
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
        request_scoped_ephemeral(ctx, request, guard.clone(), move |ui, image| {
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

fn evict_recommendations_outside(model: &slint::ModelRc<crate::PosterItem>, bounds: WindowBounds) {
    for index in 0..model.row_count() {
        if bounds.contains_keep(index) {
            continue;
        }
        if let Some(mut item) = model.row_data(index) {
            if item.image.size().width > 0 {
                item.image = Image::default();
                model.set_row_data(index, item);
            }
        }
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
