//! Fills poster models with their artwork, loaded by the artwork service off the UI thread.

use std::collections::HashMap;

use poster_artwork::{ArtworkRequest, ArtworkSize, DecodedArtwork};
use slint::{ComponentHandle, Model, ModelRc};

use crate::posters::decode_poster_headers;
use crate::ui_events::PosterKind;
use crate::{CloudStream, HomeExpanded, LiveGuide, PosterItem};

use super::bridge_context::BridgeContext;
use super::image_store::StoredPixels;

/// Where one poster sits: the model, the shelf (0 outside Home), the row and its address.
#[derive(Debug, Clone)]
struct PosterSlot {
    kind: PosterKind,
    shelf: usize,
    index: usize,
    url: String,
}

/// Which decode size `kind` uses: live-channel list rows are small 64x36 logos, other grids/rows
/// are poster tiles.
fn poster_size(kind: PosterKind) -> ArtworkSize {
    match kind {
        PosterKind::Channel => ArtworkSize::Icon,
        _ => ArtworkSize::Tile,
    }
}

/// Store key for `url` at `kind`'s size so channel icons do not collide with tile posters.
fn poster_store_key(kind: PosterKind, url: &str) -> String {
    match kind {
        PosterKind::Channel => format!("icon|{url}"),
        _ => url.to_owned(),
    }
}

/// Shows the artwork of every poster in the `kind` model: from the picture store when the address
/// is already there (shared with every other tile), else loaded at `kind`'s size off the UI thread.
/// The model's addresses are pinned for `kind`, so the pictures on screen are never evicted.
pub(crate) fn hydrate_poster_images(ctx: &BridgeContext, kind: PosterKind) {
    let Some(ui) = ctx.window() else {
        return;
    };
    if ui.get_player_open() {
        return;
    }
    let rows = poster_rows(&ui, kind);
    ctx.images.with(|store| {
        store.set_pins(
            kind,
            rows.iter()
                .map(|(_, _, item)| poster_store_key(kind, item.poster.as_str())),
        );
    });
    let referers = provider_referers(ctx);
    for (shelf, index, item) in rows {
        let slot = PosterSlot {
            kind,
            shelf,
            index,
            url: item.poster.to_string(),
        };
        let key = poster_store_key(kind, &slot.url);
        if let Some(pixels) = ctx.images.with(|store| store.get(&key)) {
            apply_image(&ui, &slot, &pixels);
            continue;
        }
        let referer = referers.get(item.provider.as_str()).map(String::as_str);
        request_tile(ctx, slot, &item, referer);
    }
}

/// Lets go of every picture `kind` showed (its model was cleared); they stay only as long as the
/// budget allows, for a quick return.
pub(crate) fn release_poster_images(ctx: &BridgeContext, kind: PosterKind) {
    ctx.images
        .with(|store| store.set_pins(kind, std::iter::empty()));
}

fn request_tile(ctx: &BridgeContext, slot: PosterSlot, item: &PosterItem, referer: Option<&str>) {
    let headers = poster_request_headers(&item.poster_headers, referer);
    let weak = ctx.ui.clone();
    let images = ctx.images.clone();
    let url = slot.url.clone();
    let key = poster_store_key(slot.kind, &slot.url);
    let request = ArtworkRequest {
        raw_url: &url,
        size: poster_size(slot.kind),
        headers,
    };
    ctx.services.artwork.request_without_memory_cache(
        request,
        Box::new(move |result| {
            let Ok(artwork) = result else {
                return; // the loader logged why; the tile keeps its placeholder
            };
            let shown = weak.upgrade_in_event_loop(move |ui| {
                if ui.get_player_open() {
                    return;
                }
                // Every tile of this address ends up with the same buffer, filed once.
                let pixels = images.with(|store| match store.get(&key) {
                    Some(stored) => stored,
                    None => store.insert(&key, StoredPixels::from_artwork(&artwork)),
                });
                apply_image(&ui, &slot, &pixels);
            });
            if let Err(error) = shown {
                tracing::debug!(%error, "window closed before a poster arrived");
            }
        }),
    );
}

/// The provider's own poster headers, plus its site as `Referer` when it named none.
fn poster_request_headers(encoded: &str, referer: Option<&str>) -> Vec<(String, String)> {
    artwork_headers(&decode_poster_headers(encoded), referer)
}

/// An artwork's own headers (the provider's `posterHeaders`), plus the provider's site as
/// `Referer` when they name none.
pub(crate) fn artwork_headers(
    own: &[(String, String)],
    referer: Option<&str>,
) -> Vec<(String, String)> {
    let mut headers = own.to_vec();
    let has_referer = headers
        .iter()
        .any(|(name, _)| name.eq_ignore_ascii_case("referer"));
    if let (false, Some(referer)) = (has_referer, referer) {
        headers.push(("Referer".to_owned(), referer.to_owned()));
    }
    headers
}

/// Header list carrying `Referer` when `referer` is present and non-empty.
pub(crate) fn referer_headers(referer: Option<&str>) -> Vec<(String, String)> {
    referer
        .filter(|value| !value.is_empty())
        .map(|value| vec![("Referer".to_owned(), value.to_owned())])
        .unwrap_or_default()
}

/// Loads one picture of the open page (not kept in the tile store) with `headers`, and hands it
/// to `on_ready` on the UI thread.
pub(crate) fn request_ephemeral_with_headers(
    ctx: &BridgeContext,
    url: &str,
    headers: Vec<(String, String)>,
    on_ready: impl FnOnce(&CloudStream, slint::Image) + Send + 'static,
) {
    request_ephemeral_sized(
        ctx,
        ArtworkRequest {
            raw_url: url,
            size: ArtworkSize::Full,
            headers,
        },
        on_ready,
    );
}

/// Loads one picture of the open page (details poster/backdrop/episodes/cast or hero slide),
/// backed by disk cache so returning from fullscreen playback never refetches over the network.
pub(crate) fn request_ephemeral_sized(
    ctx: &BridgeContext,
    request: ArtworkRequest<'_>,
    on_ready: impl FnOnce(&CloudStream, slint::Image) + Send + 'static,
) {
    if request.raw_url.is_empty() {
        return;
    }
    if ctx.window().is_some_and(|ui| ui.get_player_open()) {
        return;
    }
    if let Some(artwork) = ctx
        .services
        .artwork
        .cached_sized(request.raw_url, request.size)
    {
        if let Some(ui) = ctx.window() {
            on_ready(&ui, StoredPixels::from_artwork(&artwork).to_image());
        }
        return;
    }
    let weak = ctx.ui.clone();
    let callback: poster_artwork::ArtworkCallback = Box::new(move |result| {
        let Ok(artwork) = result else {
            return;
        };
        let pixels = StoredPixels::from_artwork(&artwork);
        let shown = weak.upgrade_in_event_loop(move |ui| {
            if !ui.get_player_open() {
                on_ready(&ui, pixels.to_image());
            }
        });
        if shown.is_err() {
            tracing::debug!("window closed before an image arrived");
        }
    });
    ctx.services.artwork.request_sized(request, callback);
}

/// Site `Referer` for a single provider, if known.
pub(crate) fn provider_referer(ctx: &BridgeContext, provider: &str) -> Option<String> {
    provider_referers(ctx).remove(provider)
}

/// Each provider's site, sent as the Referer of its posters (some hosts refuse hot-linking).
fn provider_referers(ctx: &BridgeContext) -> HashMap<String, String> {
    ctx.services
        .extensions
        .providers()
        .into_iter()
        .filter(|info| !info.main_url.is_empty())
        .map(|info| {
            (
                info.name,
                format!("{}/", info.main_url.trim_end_matches('/')),
            )
        })
        .collect()
}

pub(crate) fn stored_pixels(artwork: &DecodedArtwork) -> StoredPixels {
    StoredPixels::from_artwork(artwork)
}

fn poster_rows(ui: &CloudStream, kind: PosterKind) -> Vec<(usize, usize, PosterItem)> {
    match kind {
        PosterKind::Continue => model_rows(0, &ui.get_continue_items()),
        PosterKind::Search => model_rows(0, &ui.get_search_items()),
        PosterKind::Browse => model_rows(0, &ui.get_browse_items()),
        PosterKind::Library => model_rows(0, &ui.get_library_items()),
        PosterKind::Shelf => {
            let shelves = ui.get_home_shelves();
            shelves
                .iter()
                .enumerate()
                .flat_map(|(shelf, section)| model_rows(shelf, &section.items))
                .collect()
        }
        PosterKind::HomeExpanded => model_rows(0, &ui.global::<HomeExpanded>().get_items()),
        PosterKind::Channel => model_rows(0, &ui.global::<LiveGuide>().get_channels()),
    }
}

fn model_rows(shelf: usize, model: &ModelRc<PosterItem>) -> Vec<(usize, usize, PosterItem)> {
    model
        .iter()
        .enumerate()
        .filter(|(_, item)| !item.poster.is_empty())
        .map(|(index, item)| (shelf, index, item))
        .collect()
}

fn model_of(ui: &CloudStream, slot: &PosterSlot) -> Option<ModelRc<PosterItem>> {
    match slot.kind {
        PosterKind::Continue => Some(ui.get_continue_items()),
        PosterKind::Search => Some(ui.get_search_items()),
        PosterKind::Browse => Some(ui.get_browse_items()),
        PosterKind::Library => Some(ui.get_library_items()),
        PosterKind::Shelf => ui
            .get_home_shelves()
            .row_data(slot.shelf)
            .map(|section| section.items),
        PosterKind::HomeExpanded => Some(ui.global::<HomeExpanded>().get_items()),
        PosterKind::Channel => Some(ui.global::<LiveGuide>().get_channels()),
    }
}

/// Shows the artwork, unless the row now holds another title (the model was replaced meanwhile).
fn apply_image(ui: &CloudStream, slot: &PosterSlot, pixels: &StoredPixels) {
    let Some(model) = model_of(ui, slot) else {
        return;
    };
    let Some(mut item) = model.row_data(slot.index) else {
        return;
    };
    if !is_same_poster(item.poster.as_str(), &slot.url) {
        return;
    }
    item.image = pixels.to_image();
    model.set_row_data(slot.index, item);
}

/// True when the row still shows the poster the artwork was loaded for.
fn is_same_poster(row_poster: &str, loaded_for: &str) -> bool {
    row_poster == loaded_for
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn poster_request_headers_provider_referer_wins_over_site() {
        let own = poster_request_headers("Referer: https://cdn.test/", Some("https://site.test/"));
        assert_eq!(
            own,
            vec![("Referer".to_owned(), "https://cdn.test/".to_owned())]
        );
        let site = poster_request_headers("", Some("https://site.test/"));
        assert_eq!(
            site,
            vec![("Referer".to_owned(), "https://site.test/".to_owned())]
        );
        assert!(poster_request_headers("", None).is_empty());
    }

    #[test]
    fn is_same_poster_rejects_artwork_for_a_replaced_row() {
        assert!(is_same_poster("https://a/1.jpg", "https://a/1.jpg"));
        assert!(!is_same_poster("https://a/2.jpg", "https://a/1.jpg"));
    }
}
