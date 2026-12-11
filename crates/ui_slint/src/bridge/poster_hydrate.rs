//! Fills poster models with their artwork, loaded by the artwork service off the UI thread.

use std::collections::HashMap;

use poster_artwork::{ArtworkRequest, ArtworkSize};
use slint::{ComponentHandle, Model, ModelRc};

use crate::posters::decode_poster_headers;
use crate::ui_events::PosterKind;
use crate::{CloudStream, HomeExpanded, LiveGuide, PosterItem};
use asset_residency::WindowBounds;

use super::artwork_suspend::clear_poster_model;
use super::asset_store::{AssetHolder, AssetKey, StoredPixels};
use super::bridge_context::BridgeContext;
use super::details_lifecycle::ScopedArtworkGuard;
use super::surface_reconcile::{reconcile_surface, release_surface};
use super::view_surface::{ViewSurface, Wanted, WantedPicture};
use super::viewport_hydration::{is_poster_kind_visible, poster_window};

/// Where one poster sits: the model, the shelf (0 outside Home), the row and its address.
#[derive(Debug, Clone)]
pub(crate) struct PosterSlot {
    pub(crate) kind: PosterKind,
    pub(crate) shelf: usize,
    pub(crate) index: usize,
    pub(crate) url: String,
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
fn poster_store_key(kind: PosterKind, url: &str) -> AssetKey {
    AssetKey::new(url, poster_size(kind))
}

/// One poster model as a surface: a grid, a row, the Home shelves or the channel list.
pub(crate) struct PosterSurface(pub(crate) PosterKind);

impl ViewSurface for PosterSurface {
    fn holder(&self) -> AssetHolder {
        self.0.into()
    }

    fn window(&self, ctx: &BridgeContext, ui: &CloudStream) -> Option<WindowBounds> {
        let kind = self.0;
        if !is_poster_kind_visible(ui, kind) {
            ctx.session.borrow_mut().viewports.clear_poster_bound(kind);
            return None;
        }
        let bounds = poster_window(ui, &ctx.session.borrow().viewports, kind);
        ctx.session
            .borrow_mut()
            .viewports
            .update_poster_bound(kind, bounds);
        Some(bounds)
    }

    fn clear_outside(&self, ui: &CloudStream, bounds: WindowBounds) {
        evict_posters_outside(ui, self.0, bounds);
    }

    fn wanted(&self, ctx: &BridgeContext, ui: &CloudStream, bounds: WindowBounds) -> Wanted {
        let kind = self.0;
        let rows = hydrate_poster_rows(ui, kind, bounds);
        let referers = if rows.is_empty() {
            HashMap::new()
        } else {
            provider_referers(ctx)
        };
        let missing = rows
            .into_iter()
            .map(|(shelf, index, item)| {
                let referer = referers.get(item.provider.as_str()).map(String::as_str);
                wanted_poster(kind, (shelf, index), &item, referer)
            })
            .collect();
        Wanted {
            keep: keep_poster_keys(ui, kind, bounds),
            missing,
        }
    }
}

/// The picture of row `index` of shelf `shelf` (0 outside Home).
fn wanted_poster(
    kind: PosterKind,
    (shelf, index): (usize, usize),
    item: &PosterItem,
    referer: Option<&str>,
) -> WantedPicture {
    let slot = PosterSlot {
        kind,
        shelf,
        index,
        url: item.poster.to_string(),
    };
    WantedPicture {
        key: poster_store_key(kind, &slot.url),
        // The shelves scroll as rows of posters; each flat model as rows of one item.
        position: if kind == PosterKind::Shelf {
            shelf
        } else {
            index
        },
        headers: poster_request_headers(&item.poster_headers, referer),
        apply: Box::new(move |ui, pixels| apply_image(ui, &slot, pixels)),
    }
}

/// Shows the artwork of visible posters in the `kind` model (plus overscan) and clears decoded
/// images far outside the viewport. A screen off view lets go of all of them.
pub(crate) fn hydrate_poster_images(ctx: &BridgeContext, kind: PosterKind) {
    reconcile_surface(ctx, &PosterSurface(kind));
}

/// Lets go of every picture `kind` showed (its model was cleared) and cancels its queued
/// downloads; they stay only as long as the budget allows, for a quick return.
pub(crate) fn release_poster_images(ctx: &BridgeContext, kind: PosterKind) {
    release_surface(ctx, kind.into());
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

struct ScopedRequestSpec<'a> {
    request: ArtworkRequest<'a>,
    guard: ScopedArtworkGuard,
    tier: poster_artwork::DiskCacheTier,
}

/// Loads one Layer 2 persistent scoped image (e.g. Home hero) backed by `<data>/artwork/`
/// without caching pixels in `ArtworkLoader` RAM.
pub(crate) fn request_scoped_persistent(
    ctx: &BridgeContext,
    request: ArtworkRequest<'_>,
    guard: ScopedArtworkGuard,
    on_ready: impl FnOnce(&CloudStream, slint::Image) + Send + 'static,
) {
    request_scoped_with_tier(
        ctx,
        ScopedRequestSpec {
            request,
            guard,
            tier: poster_artwork::DiskCacheTier::Persistent,
        },
        on_ready,
    );
}

/// Loads one Layer 3 ephemeral Details image backed exclusively by `<data>/cache/details_artwork/`
/// without touching Layer 2's persistent disk cache or `ArtworkLoader` RAM.
pub(crate) fn request_scoped_ephemeral(
    ctx: &BridgeContext,
    request: ArtworkRequest<'_>,
    guard: ScopedArtworkGuard,
    on_ready: impl FnOnce(&CloudStream, slint::Image) + Send + 'static,
) {
    request_scoped_with_tier(
        ctx,
        ScopedRequestSpec {
            request,
            guard,
            tier: poster_artwork::DiskCacheTier::Ephemeral,
        },
        on_ready,
    );
}

fn request_scoped_with_tier(
    ctx: &BridgeContext,
    spec: ScopedRequestSpec<'_>,
    on_ready: impl FnOnce(&CloudStream, slint::Image) + Send + 'static,
) {
    if spec.request.raw_url.is_empty() || !spec.guard.is_current() {
        return;
    }
    if ctx.window().is_some_and(|ui| ui.get_player_open()) {
        return;
    }
    let weak = ctx.ui.clone();
    let scope = spec.guard.scope;
    let guard = spec.guard;
    let callback: poster_artwork::ArtworkCallback = Box::new(move |result| {
        let Ok(artwork) = result else {
            return;
        };
        if !guard.is_current() {
            return;
        }
        let pixels = StoredPixels::from_artwork(&artwork);
        let shown = weak.upgrade_in_event_loop(move |ui| {
            if !ui.get_player_open() && guard.is_current() {
                on_ready(&ui, pixels.to_image());
            }
        });
        if shown.is_err() {
            tracing::debug!("window closed before an image arrived");
        }
    });
    match spec.tier {
        poster_artwork::DiskCacheTier::Ephemeral => ctx
            .services
            .artwork
            .request_scoped_ephemeral_disk(spec.request, scope, callback),
        _ => {
            ctx.services
                .artwork
                .request_scoped_without_memory_cache(spec.request, scope, callback)
        }
    }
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

fn evict_posters_outside(ui: &CloudStream, kind: PosterKind, bounds: WindowBounds) {
    if kind == PosterKind::Shelf {
        let shelves = ui.get_home_shelves();
        for (shelf, section) in shelves.iter().enumerate() {
            if !bounds.contains_keep(shelf) {
                clear_poster_model(&section.items);
            }
        }
        return;
    }
    let Some(model) = flat_poster_model(ui, kind) else {
        return;
    };
    for index in 0..model.row_count() {
        if bounds.contains_keep(index) {
            continue;
        }
        if let Some(mut item) = model.row_data(index) {
            if item.image.size().width > 0 {
                item.image = slint::Image::default();
                model.set_row_data(index, item);
            }
        }
    }
}

fn keep_poster_keys(ui: &CloudStream, kind: PosterKind, bounds: WindowBounds) -> Vec<AssetKey> {
    if kind == PosterKind::Shelf {
        let shelves = ui.get_home_shelves();
        return bounds
            .keep_range()
            .filter_map(|shelf| shelves.row_data(shelf))
            .flat_map(|section| {
                section
                    .items
                    .iter()
                    .filter(|item| !item.poster.is_empty())
                    .map(|item| poster_store_key(kind, item.poster.as_str()))
                    .collect::<Vec<_>>()
            })
            .collect();
    }
    let Some(model) = flat_poster_model(ui, kind) else {
        return Vec::new();
    };
    bounds
        .keep_range()
        .filter_map(|index| model.row_data(index))
        .filter(|item| !item.poster.is_empty())
        .map(|item| poster_store_key(kind, item.poster.as_str()))
        .collect()
}

fn hydrate_poster_rows(
    ui: &CloudStream,
    kind: PosterKind,
    bounds: WindowBounds,
) -> Vec<(usize, usize, PosterItem)> {
    if kind == PosterKind::Shelf {
        let shelves = ui.get_home_shelves();
        return bounds
            .hydrate_range()
            .filter_map(|shelf| shelves.row_data(shelf).map(|section| (shelf, section)))
            .flat_map(|(shelf, section)| missing_model_rows(shelf, &section.items))
            .collect();
    }
    let Some(model) = flat_poster_model(ui, kind) else {
        return Vec::new();
    };
    bounds
        .hydrate_range()
        .filter_map(|index| model.row_data(index).map(|item| (0, index, item)))
        .filter(|(_, _, item)| !item.poster.is_empty() && item.image.size().width == 0)
        .collect()
}

fn flat_poster_model(ui: &CloudStream, kind: PosterKind) -> Option<ModelRc<PosterItem>> {
    match kind {
        PosterKind::Continue => Some(ui.get_continue_items()),
        PosterKind::Search => Some(ui.get_search_items()),
        PosterKind::Browse => Some(ui.get_browse_items()),
        PosterKind::Library => Some(ui.get_library_items()),
        PosterKind::HomeExpanded => Some(ui.global::<HomeExpanded>().get_items()),
        PosterKind::Channel => Some(ui.global::<LiveGuide>().get_channels()),
        PosterKind::Shelf => None,
    }
}

fn missing_model_rows(
    shelf: usize,
    model: &ModelRc<PosterItem>,
) -> Vec<(usize, usize, PosterItem)> {
    model
        .iter()
        .enumerate()
        .filter(|(_, item)| !item.poster.is_empty() && item.image.size().width == 0)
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

    #[test]
    fn shelf_posters_load_by_shelf_and_flat_models_by_row() {
        let item = PosterItem {
            poster: "https://img.test/a.jpg".into(),
            ..PosterItem::default()
        };
        let shelf = wanted_poster(PosterKind::Shelf, (3, 7), &item, None);
        assert_eq!(shelf.position, 3);
        assert_eq!(
            shelf.key,
            AssetKey::new("https://img.test/a.jpg", ArtworkSize::Tile)
        );
        let grid = wanted_poster(PosterKind::Browse, (0, 7), &item, None);
        assert_eq!(grid.position, 7);
        let channel = wanted_poster(PosterKind::Channel, (0, 2), &item, None);
        assert_eq!(channel.key.size(), ArtworkSize::Icon);
    }
}
