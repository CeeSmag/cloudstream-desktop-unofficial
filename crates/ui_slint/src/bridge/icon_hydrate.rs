//! Fills the Extensions lists with repository and plugin icons, loaded off the UI thread at
//! `ArtworkSize::Icon` and shared through the picture store (pinned per list while shown).
//!
//! An icon answer is applied on the UI thread, and only to a row that still carries the address
//! it was loaded for: lists are rebuilt whenever a search, filter or install changes them, so an
//! answer may arrive for a row that now shows another plugin.

use poster_artwork::{ArtworkRequest, ArtworkSize, DecodedArtwork};
use slint::{ComponentHandle, Model, ModelRc};

use crate::ui_events::IconList;
use crate::{AvailablePlugin, CloudStream, PluginItem, RepoDetail, RepositoryItem};
use asset_residency::WindowBounds;

use super::asset_store::{AssetHolder, AssetKey, SharedAssetStore, StoredPixels};
use super::bridge_context::BridgeContext;
use super::poster_hydrate::stored_pixels;
use super::viewport_hydration::{icon_window, is_icon_list_visible};

type Pixels = StoredPixels;

/// A list row that can show an icon.
pub(crate) trait IconRow {
    /// The address it shows; empty when it has no icon.
    fn icon_url(&self) -> &str;
    /// True when the row already has a decoded icon attached.
    fn has_icon(&self) -> bool;
    /// Shows the loaded picture instead of the fallback glyph.
    fn show_icon(&mut self, pixels: &Pixels);
    /// Drops the decoded picture back to the fallback glyph.
    fn clear_icon(&mut self);
}

macro_rules! icon_row {
    ($row:ty) => {
        impl IconRow for $row {
            fn icon_url(&self) -> &str {
                self.icon_url.as_str()
            }
            fn has_icon(&self) -> bool {
                self.has_icon
            }
            fn show_icon(&mut self, pixels: &Pixels) {
                self.icon = pixels.to_image();
                self.has_icon = true;
            }
            fn clear_icon(&mut self) {
                self.icon = slint::Image::default();
                self.has_icon = false;
            }
        }
    };
}

icon_row!(RepositoryItem);
icon_row!(AvailablePlugin);
icon_row!(PluginItem);

/// Where an icon goes inside its list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum IconTarget {
    Row(usize),
    /// The open repository's header.
    Header,
}

#[derive(Debug, Clone)]
struct IconSlot {
    list: IconList,
    target: IconTarget,
    url: String,
}

/// Shows the icons of visible rows in `list` (plus overscan) and evicts rows outside the keep
/// window. Offscreen lists release their pins immediately.
pub(crate) fn hydrate_icons(ctx: &BridgeContext, list: IconList) {
    let Some(ui) = ctx.window() else {
        return;
    };
    if !is_icon_list_visible(&ui, list) {
        release_icons(ctx, list);
        ctx.session.borrow_mut().viewports.clear_icon_bound(list);
        return;
    }
    let bounds = icon_window(&ui, &ctx.session.borrow().viewports, list);
    ctx.session
        .borrow_mut()
        .viewports
        .update_icon_bound(list, bounds);
    evict_icons_outside(&ui, list, bounds);
    for slot in show_stored_icons_in_window(&ui, &ctx.images, list, Some(bounds)) {
        request_icon(ctx, slot);
    }
}

/// Pins the icons of `list` and shows those the store already holds; returns the ones still
/// to be loaded.
#[cfg(test)]
fn show_stored_icons(ui: &CloudStream, images: &SharedAssetStore, list: IconList) -> Vec<IconSlot> {
    show_stored_icons_in_window(ui, images, list, None)
}

fn show_stored_icons_in_window(
    ui: &CloudStream,
    images: &SharedAssetStore,
    list: IconList,
    bounds: Option<WindowBounds>,
) -> Vec<IconSlot> {
    let slots = icon_slots(ui, list);
    images.with(|store| {
        store.reconcile(
            list.into(),
            slots
                .iter()
                .filter(|slot| slot_in_keep(slot.target, bounds))
                .map(|slot| store_key(&slot.url)),
        );
    });
    slots
        .into_iter()
        .filter(|slot| slot_in_hydrate(slot.target, bounds) && !slot_already_loaded(ui, slot))
        .filter_map(
            |slot| match images.with(|store| store.get(&store_key(&slot.url))) {
                Some(pixels) => {
                    apply_icon(ui, &slot, &pixels);
                    None
                }
                None => Some(slot),
            },
        )
        .collect()
}

fn slot_in_keep(target: IconTarget, bounds: Option<WindowBounds>) -> bool {
    match (target, bounds) {
        (IconTarget::Header, _) | (_, None) => true,
        (IconTarget::Row(index), Some(window)) => window.contains_keep(index),
    }
}

fn slot_in_hydrate(target: IconTarget, bounds: Option<WindowBounds>) -> bool {
    match (target, bounds) {
        (IconTarget::Header, _) | (_, None) => true,
        (IconTarget::Row(index), Some(window)) => window.contains_hydrate(index),
    }
}

fn slot_already_loaded(ui: &CloudStream, slot: &IconSlot) -> bool {
    let detail = ui.global::<RepoDetail>();
    let IconTarget::Row(index) = slot.target else {
        return detail.get_has_icon();
    };
    match slot.list {
        IconList::Repositories => ui
            .get_repositories()
            .row_data(index)
            .is_some_and(|r| r.has_icon()),
        IconList::Catalog => ui
            .get_available_plugins()
            .row_data(index)
            .is_some_and(|r| r.has_icon()),
        IconList::Installed => ui
            .get_plugins()
            .row_data(index)
            .is_some_and(|r| r.has_icon()),
        IconList::RepositoryDetail => detail
            .get_plugins()
            .row_data(index)
            .is_some_and(|r| r.has_icon()),
    }
}

fn evict_icons_outside(ui: &CloudStream, list: IconList, bounds: WindowBounds) {
    match list {
        IconList::Repositories => evict_rows_outside(&ui.get_repositories(), bounds),
        IconList::Catalog => evict_rows_outside(&ui.get_available_plugins(), bounds),
        IconList::Installed => evict_rows_outside(&ui.get_plugins(), bounds),
        IconList::RepositoryDetail => {
            evict_rows_outside(&ui.global::<RepoDetail>().get_plugins(), bounds);
        }
    }
}

fn evict_rows_outside<T: IconRow + Clone + 'static>(model: &ModelRc<T>, bounds: WindowBounds) {
    for index in 0..model.row_count() {
        if bounds.contains_keep(index) {
            continue;
        }
        if let Some(mut row) = model.row_data(index) {
            if row.has_icon() {
                row.clear_icon();
                model.set_row_data(index, row);
            }
        }
    }
}

/// Lets go of the icons `list` showed (it was closed); they stay only as the budget allows.
pub(crate) fn release_icons(ctx: &BridgeContext, list: IconList) {
    unpin_icons(&ctx.images, list);
}

fn unpin_icons(images: &SharedAssetStore, list: IconList) {
    images.with(|store| store.release_holder(&list.into()));
}

/// Icons are filed apart from poster tiles of the same address, which are decoded larger.
fn store_key(url: &str) -> AssetKey {
    AssetKey::new(url, ArtworkSize::Icon)
}

fn icon_slots(ui: &CloudStream, list: IconList) -> Vec<IconSlot> {
    let detail = ui.global::<RepoDetail>();
    let rows = match list {
        IconList::Repositories => row_urls(&ui.get_repositories()),
        IconList::Catalog => row_urls(&ui.get_available_plugins()),
        IconList::Installed => row_urls(&ui.get_plugins()),
        IconList::RepositoryDetail => row_urls(&detail.get_plugins()),
    };
    let mut slots: Vec<IconSlot> = rows
        .into_iter()
        .map(|(index, url)| IconSlot {
            list,
            target: IconTarget::Row(index),
            url,
        })
        .collect();
    let header = detail.get_icon_url().to_string();
    if list == IconList::RepositoryDetail && !header.is_empty() {
        slots.push(IconSlot {
            list,
            target: IconTarget::Header,
            url: header,
        });
    }
    slots
}

fn row_urls<T: IconRow + Clone + 'static>(model: &ModelRc<T>) -> Vec<(usize, String)> {
    model
        .iter()
        .enumerate()
        .filter(|(_, row)| !row.icon_url().is_empty())
        .map(|(index, row)| (index, row.icon_url().to_owned()))
        .collect()
}

fn request_icon(ctx: &BridgeContext, slot: IconSlot) {
    let weak = ctx.ui.clone();
    let images = ctx.images.clone();
    let url = slot.url.clone();
    let request = ArtworkRequest {
        raw_url: &url,
        size: ArtworkSize::Icon,
        headers: Vec::new(),
    };
    ctx.services.artwork.request_without_memory_cache(
        request,
        Box::new(move |result| {
            let Ok(artwork) = result else {
                return; // the loader logged why; the row keeps its fallback glyph
            };
            let shown = weak.upgrade_in_event_loop(move |ui| {
                if !is_icon_list_visible(&ui, slot.list) {
                    return;
                }
                let holder = AssetHolder::from(slot.list);
                if !images.with(|store| store.is_held_by(&holder, &store_key(&slot.url))) {
                    return;
                }
                show_loaded_icon(&ui, &images, &slot, &artwork);
            });
            if let Err(error) = shown {
                tracing::debug!(%error, "window closed before an icon arrived");
            }
        }),
    );
}

/// Files a loaded icon in the store (one buffer per address, however many rows asked) and shows
/// it, if its row still carries that address. Runs on the UI thread.
fn show_loaded_icon(
    ui: &CloudStream,
    images: &SharedAssetStore,
    slot: &IconSlot,
    artwork: &DecodedArtwork,
) {
    let key = store_key(&slot.url);
    let Some(pixels) = images.with(|store| store.insert(key, stored_pixels(artwork))) else {
        return; // the list let go of this icon while it was loading
    };
    apply_icon(ui, slot, &pixels);
}

fn apply_icon(ui: &CloudStream, slot: &IconSlot, pixels: &Pixels) {
    let detail = ui.global::<RepoDetail>();
    let IconTarget::Row(index) = slot.target else {
        if is_same_icon(&detail.get_icon_url(), &slot.url) {
            detail.set_icon(pixels.to_image());
            detail.set_has_icon(true);
        }
        return;
    };
    let _ = match slot.list {
        IconList::Repositories => apply_row(&ui.get_repositories(), index, &slot.url, pixels),
        IconList::Catalog => apply_row(&ui.get_available_plugins(), index, &slot.url, pixels),
        IconList::Installed => apply_row(&ui.get_plugins(), index, &slot.url, pixels),
        IconList::RepositoryDetail => apply_row(&detail.get_plugins(), index, &slot.url, pixels),
    };
}

/// Shows `pixels` in row `index` if it still carries `loaded_for`; true when it was shown.
fn apply_row<T: IconRow + Clone + 'static>(
    model: &ModelRc<T>,
    index: usize,
    loaded_for: &str,
    pixels: &Pixels,
) -> bool {
    let Some(mut row) = model.row_data(index) else {
        return false;
    };
    if !is_same_icon(row.icon_url(), loaded_for) {
        return false;
    }
    row.show_icon(pixels);
    model.set_row_data(index, row);
    true
}

/// True when the row still shows the icon the picture was loaded for.
fn is_same_icon(row_url: &str, loaded_for: &str) -> bool {
    !loaded_for.is_empty() && row_url == loaded_for
}

#[cfg(test)]
#[path = "icon_hydrate_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "icon_hydrate_window_tests.rs"]
mod window_tests;
