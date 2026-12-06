//! One decoded picture per poster address, shared by every tile that shows it.
//!
//! Memory rule: the pictures held are those on screen (pinned) plus a few just released (kept, up
//! to the budget, so going back is instant). A pin is owned by a screen (`ImageOwner`: a poster model or an icon list): the owner
//! lists the addresses it shows, and replacing that list is how a screen lets go. Only unpinned
//! pictures are ever evicted, least recently used first, so what the viewer sees never vanishes.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, PoisonError};

use poster_artwork::{DecodedArtwork, PixelFormat};
use slint::{Rgb8Pixel, Rgba8Pixel, SharedPixelBuffer};

use crate::ui_events::ImageOwner;

/// Decoded image pixels kept in the UI store: 3-byte RGB8 for opaque artwork, 4-byte RGBA8 when
/// transparency is present.
#[derive(Clone)]
pub(crate) enum StoredPixels {
    Rgb8(SharedPixelBuffer<Rgb8Pixel>),
    Rgba8(SharedPixelBuffer<Rgba8Pixel>),
}

impl StoredPixels {
    /// Copies `artwork` into a Slint shared buffer matching its pixel format.
    pub(crate) fn from_artwork(artwork: &DecodedArtwork) -> Self {
        match artwork.format {
            PixelFormat::Rgb8 => Self::Rgb8(SharedPixelBuffer::<Rgb8Pixel>::clone_from_slice(
                &artwork.pixels,
                artwork.width,
                artwork.height,
            )),
            PixelFormat::Rgba8 => Self::Rgba8(SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(
                &artwork.pixels,
                artwork.width,
                artwork.height,
            )),
        }
    }

    /// Raw pixel memory held by this buffer.
    pub(crate) fn byte_size(&self) -> usize {
        match self {
            Self::Rgb8(buffer) => buffer.as_bytes().len(),
            Self::Rgba8(buffer) => buffer.as_bytes().len(),
        }
    }

    /// Wraps the shared buffer in a Slint image without copying pixels.
    pub(crate) fn to_image(&self) -> slint::Image {
        match self {
            Self::Rgb8(buffer) => slint::Image::from_rgb8(buffer.clone()),
            Self::Rgba8(buffer) => slint::Image::from_rgba8(buffer.clone()),
        }
    }

    #[cfg(test)]
    pub(crate) fn as_ptr(&self) -> *const u8 {
        match self {
            Self::Rgb8(buffer) => buffer.as_bytes().as_ptr(),
            Self::Rgba8(buffer) => buffer.as_bytes().as_ptr(),
        }
    }
}

struct Entry {
    pixels: StoredPixels,
    bytes: usize,
    last_used: u64,
}

/// The pictures, their pins and the byte budget for those not pinned.
pub(crate) struct ImageStore {
    budget_bytes: usize,
    used_bytes: usize,
    clock: u64,
    entries: HashMap<String, Entry>,
    pins: HashMap<ImageOwner, HashSet<String>>,
}

impl ImageStore {
    pub(crate) fn new(budget_bytes: usize) -> Self {
        Self {
            budget_bytes,
            used_bytes: 0,
            clock: 0,
            entries: HashMap::new(),
            pins: HashMap::new(),
        }
    }

    /// The picture for `url`, marked as just used.
    pub(crate) fn get(&mut self, url: &str) -> Option<StoredPixels> {
        self.clock += 1;
        let now = self.clock;
        self.entries.get_mut(url).map(|entry| {
            entry.last_used = now;
            entry.pixels.clone()
        })
    }

    /// Files `pixels` under `url` and returns the buffer every tile of that address shares: the one
    /// already stored when there is one, else `pixels`.
    pub(crate) fn insert(&mut self, url: &str, pixels: StoredPixels) -> StoredPixels {
        if let Some(stored) = self.get(url) {
            return stored;
        }
        let bytes = pixels.byte_size();
        self.entries.insert(
            url.to_owned(),
            Entry {
                pixels: pixels.clone(),
                bytes,
                last_used: self.clock,
            },
        );
        self.used_bytes += bytes;
        self.evict_over_budget();
        pixels
    }

    /// Sets the addresses `owner` shows, replacing what it listed before; released pictures can be
    /// evicted from now on.
    pub(crate) fn set_pins(
        &mut self,
        owner: impl Into<ImageOwner>,
        urls: impl IntoIterator<Item = String>,
    ) {
        self.pins.insert(owner.into(), urls.into_iter().collect());
        self.evict_over_budget();
    }

    /// Drops every entry not currently pinned by any active screen, freeing inactive-tab pixel
    /// buffers from RAM immediately while leaving active viewport pins intact. Returns how many
    /// entries were evicted.
    pub(crate) fn evict_unpinned(&mut self) -> usize {
        let victims: Vec<String> = self
            .entries
            .keys()
            .filter(|url| !self.is_pinned(url))
            .cloned()
            .collect();
        let mut removed = 0;
        for url in victims {
            if let Some(entry) = self.entries.remove(&url) {
                self.used_bytes = self.used_bytes.saturating_sub(entry.bytes);
                removed += 1;
            }
        }
        if self.entries.is_empty() {
            self.entries.shrink_to_fit();
        }
        removed
    }

    /// Drops every pin and every stored pixel buffer (used when suspending UI artwork during
    /// fullscreen video playback).
    pub(crate) fn clear_all(&mut self) {
        self.pins.clear();
        self.entries.clear();
        self.entries.shrink_to_fit();
        self.used_bytes = 0;
    }

    /// Whether any screen shows `url`.
    pub(crate) fn is_pinned(&self, url: &str) -> bool {
        self.pins.values().any(|urls| urls.contains(url))
    }

    /// Whether `owner` still pins `url` in its active viewport window.
    pub(crate) fn is_pinned_by(&self, owner: impl Into<ImageOwner>, url: &str) -> bool {
        let owner = owner.into();
        self.pins.get(&owner).is_some_and(|urls| urls.contains(url))
    }

    /// Bytes of pixels held.
    #[cfg(test)]
    pub(crate) fn used_bytes(&self) -> usize {
        self.used_bytes
    }

    /// Pictures held.
    #[cfg(test)]
    pub(crate) fn len(&self) -> usize {
        self.entries.len()
    }

    fn evict_over_budget(&mut self) {
        while self.used_bytes > self.budget_bytes {
            let Some(victim) = self.least_recently_used_unpinned() else {
                tracing::trace!(
                    used_bytes = self.used_bytes,
                    budget_bytes = self.budget_bytes,
                    "pictures on screen exceed the budget; none can be evicted"
                );
                return;
            };
            if let Some(entry) = self.entries.remove(&victim) {
                self.used_bytes = self.used_bytes.saturating_sub(entry.bytes);
            }
        }
    }

    fn least_recently_used_unpinned(&self) -> Option<String> {
        self.entries
            .iter()
            .filter(|(url, _)| !self.is_pinned(url))
            .min_by_key(|(_, entry)| entry.last_used)
            .map(|(url, _)| url.clone())
    }
}

/// The store, shared with the threads that finish downloads.
#[derive(Clone)]
pub(crate) struct SharedImageStore(Arc<Mutex<ImageStore>>);

impl SharedImageStore {
    pub(crate) fn new(budget_bytes: usize) -> Self {
        Self(Arc::new(Mutex::new(ImageStore::new(budget_bytes))))
    }

    /// Runs `action` with the store locked.
    pub(crate) fn with<R>(&self, action: impl FnOnce(&mut ImageStore) -> R) -> R {
        let mut store = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        action(&mut store)
    }
}

#[cfg(test)]
#[path = "image_store_tests.rs"]
mod tests;
