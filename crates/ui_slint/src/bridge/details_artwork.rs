//! Ephemeral artwork hydration (poster, backdrop, visible episode stills, cast portraits) for Details.
//!
//! Every request is tagged with the Details page's [`poster_artwork::ArtworkScope`] (or the active
//! episode chunk's sub-scope) and bypasses `ArtworkLoader`'s RAM cache so closing or switching
//! titles cancels queued/in-flight work and leaves zero decoded images behind.

use poster_artwork::{ArtworkRequest, ArtworkSize};
use slint::{Image, Model};

use crate::viewport_window::WindowBounds;
use crate::CloudStream;

use super::bridge_context::BridgeContext;
use super::details_lifecycle::{details_artwork_guard, episode_chunk_artwork_guard};
use super::poster_hydrate::{
    artwork_headers, provider_referer, referer_headers, request_scoped_ephemeral,
};

/// Hydrates the poster and wide backdrop of the currently open title page.
pub(crate) fn show_details_artwork(ctx: &BridgeContext, ui: &CloudStream) {
    ui.set_details_poster(Image::default());
    ui.set_details_backdrop(Image::default());
    let (provider, poster_url, background_url, own_headers) = {
        let session = ctx.session.borrow();
        (
            session.details.provider.clone(),
            session.details.poster_url.clone(),
            session.details.background_url.clone(),
            session.details.extras.poster_headers.clone(),
        )
    };
    let referer = provider_referer(ctx, &provider);
    // The provider's `posterHeaders` apply to the poster, the background and the logo.
    let headers = artwork_headers(&own_headers, referer.as_deref());
    let guard = details_artwork_guard(ctx);
    if let Some(url) = poster_url.as_deref().filter(|u| !u.is_empty()) {
        let request = ArtworkRequest {
            raw_url: url,
            size: ArtworkSize::Full,
            headers: headers.clone(),
        };
        request_scoped_ephemeral(ctx, request, guard.clone(), move |ui, image| {
            ui.set_details_poster(image);
        });
    }
    if let Some(url) = background_url
        .as_deref()
        .filter(|u| !u.is_empty() && Some(*u) != poster_url.as_deref())
    {
        let request = ArtworkRequest {
            raw_url: url,
            size: ArtworkSize::Hero,
            headers,
        };
        request_scoped_ephemeral(ctx, request, guard, move |ui, image| {
            ui.set_details_backdrop(image);
        });
    }
}

/// Evicts episode thumbnails outside `bounds.keep_range()` and hydrates missing ones inside
/// `bounds.hydrate_range()`.
pub(crate) fn hydrate_episode_thumbnails_in_window(
    ctx: &BridgeContext,
    ui: &CloudStream,
    bounds: WindowBounds,
) {
    let model = ui.get_episodes();
    evict_episodes_outside(&model, bounds);
    let provider = ctx.session.borrow().details.provider.clone();
    let referer = provider_referer(ctx, &provider);
    let headers = referer_headers(referer.as_deref());
    let guard = episode_chunk_artwork_guard(ctx);
    for index in bounds.hydrate_range() {
        let Some(item) = model.row_data(index) else {
            continue;
        };
        let url = item.poster.to_string();
        if url.is_empty() || item.image.size().width > 0 {
            continue;
        }
        let expected = url.clone();
        let request = ArtworkRequest {
            raw_url: &url,
            size: ArtworkSize::EpisodeThumb,
            headers: headers.clone(),
        };
        request_scoped_ephemeral(ctx, request, guard.clone(), move |ui, image| {
            let episodes = ui.get_episodes();
            if let Some(mut row) = episodes.row_data(index) {
                if row.poster.as_str() == expected {
                    row.image = image;
                    episodes.set_row_data(index, row);
                }
            }
        });
    }
}

fn evict_episodes_outside(model: &slint::ModelRc<crate::EpisodeItem>, bounds: WindowBounds) {
    for index in 0..model.row_count() {
        if bounds.contains_keep(index) {
            continue;
        }
        if let Some(mut row) = model.row_data(index) {
            if row.image.size().width > 0 {
                row.image = Image::default();
                model.set_row_data(index, row);
            }
        }
    }
}

/// Evicts decoded circular portraits when the Cast strip scrolls outside the keep band.
pub(crate) fn evict_cast_portraits(ui: &CloudStream) {
    let model = ui.get_details_cast_items();
    for index in 0..model.row_count() {
        if let Some(mut row) = model.row_data(index) {
            if row.image.size().width > 0 {
                row.image = Image::default();
                model.set_row_data(index, row);
            }
        }
    }
}

/// Hydrates missing circular portraits for the cast strip (called only when Cast is near view).
pub(crate) fn hydrate_cast_portraits(ctx: &BridgeContext, ui: &CloudStream) {
    let provider = ctx.session.borrow().details.provider.clone();
    let referer = provider_referer(ctx, &provider);
    let headers = referer_headers(referer.as_deref());
    let guard = details_artwork_guard(ctx);
    let model = ui.get_details_cast_items();
    for (index, item) in model.iter().enumerate() {
        let url = item.photo_url.to_string();
        if url.is_empty() || item.image.size().width > 0 {
            continue;
        }
        let expected = url.clone();
        let request = ArtworkRequest {
            raw_url: &url,
            size: ArtworkSize::Avatar,
            headers: headers.clone(),
        };
        request_scoped_ephemeral(ctx, request, guard.clone(), move |ui, image| {
            let cast = ui.get_details_cast_items();
            if let Some(mut row) = cast.row_data(index) {
                if row.photo_url.as_str() == expected {
                    row.image = image;
                    cast.set_row_data(index, row);
                }
            }
        });
    }
}
