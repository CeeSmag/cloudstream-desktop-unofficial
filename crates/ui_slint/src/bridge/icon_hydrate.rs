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

use super::bridge_context::BridgeContext;
use super::image_store::{SharedImageStore, StoredPixels};
use super::poster_hydrate::stored_pixels;

type Pixels = StoredPixels;

/// Icons are filed apart from poster tiles of the same address, which are decoded larger.
const STORE_KEY_PREFIX: &str = "icon|";

/// A list row that can show an icon.
pub(crate) trait IconRow {
    /// The address it shows; empty when it has no icon.
    fn icon_url(&self) -> &str;
    /// Shows the loaded picture instead of the fallback glyph.
    fn show_icon(&mut self, pixels: &Pixels);
}

macro_rules! icon_row {
    ($row:ty) => {
        impl IconRow for $row {
            fn icon_url(&self) -> &str {
                self.icon_url.as_str()
            }
            fn show_icon(&mut self, pixels: &Pixels) {
                self.icon = pixels.to_image();
                self.has_icon = true;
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

/// Shows the icon of every row of `list`: from the picture store when it is there, else loaded
/// off the UI thread. The list's icons are pinned so the ones on screen are never evicted.
pub(crate) fn hydrate_icons(ctx: &BridgeContext, list: IconList) {
    let Some(ui) = ctx.window() else {
        return;
    };
    if ui.get_player_open() {
        return;
    }
    for slot in show_stored_icons(&ui, &ctx.images, list) {
        request_icon(ctx, slot);
    }
}

/// Pins the icons of `list` and shows those the store already holds; returns the ones still
/// to be loaded.
fn show_stored_icons(ui: &CloudStream, images: &SharedImageStore, list: IconList) -> Vec<IconSlot> {
    let slots = icon_slots(ui, list);
    images.with(|store| {
        store.set_pins(list, slots.iter().map(|slot| store_key(&slot.url)));
    });
    slots
        .into_iter()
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

/// Lets go of the icons `list` showed (it was closed); they stay only as the budget allows.
pub(crate) fn release_icons(ctx: &BridgeContext, list: IconList) {
    unpin_icons(&ctx.images, list);
}

fn unpin_icons(images: &SharedImageStore, list: IconList) {
    images.with(|store| store.set_pins(list, std::iter::empty()));
}

fn store_key(url: &str) -> String {
    format!("{STORE_KEY_PREFIX}{url}")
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
                if !ui.get_player_open() {
                    show_loaded_icon(&ui, &images, &slot, &artwork);
                }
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
    images: &SharedImageStore,
    slot: &IconSlot,
    artwork: &DecodedArtwork,
) {
    let key = store_key(&slot.url);
    let pixels = images.with(|store| match store.get(&key) {
        Some(stored) => stored,
        None => store.insert(&key, stored_pixels(artwork)),
    });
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
