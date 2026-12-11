//! Tiny previews of poster tiles: a 16x24 RGB average of each tile once it loaded, shown (scaled
//! up, so naturally blurred) when the tile is asked for again until the full picture is back, so a
//! poster scrolled back into view is never a blank box while it reloads.
//!
//! Bounded by [`MAX_PLACEHOLDER_BYTES`] (least recently used out first) and emptied while the
//! player is open. The lock is held for one map action only, never together with the asset
//! store's lock.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

use slint::{Rgb8Pixel, SharedPixelBuffer};

use super::asset_store::{AssetKey, StoredPixels};

/// Width of a preview in pixels (a poster tile is 2:3).
pub(crate) const PLACEHOLDER_WIDTH: usize = 16;
/// Height of a preview in pixels.
pub(crate) const PLACEHOLDER_HEIGHT: usize = 24;
/// Memory for every preview together, addresses included (about 3,000 previews).
pub(crate) const MAX_PLACEHOLDER_BYTES: usize = 4 * 1024 * 1024;

const RGB: usize = 3;

/// True when `image` is a full picture, not empty and not a preview: a spot showing a preview
/// still needs its picture.
pub(crate) fn is_full_picture(image: &slint::Image) -> bool {
    usize::try_from(image.size().width).is_ok_and(|width| width > PLACEHOLDER_WIDTH)
}

/// The average colour of each block of `pixels` (`channels` bytes per pixel, the first three RGB)
/// as a `PLACEHOLDER_WIDTH` x `PLACEHOLDER_HEIGHT` RGB image; `None` for an empty or short buffer.
pub(crate) fn box_shrink(
    pixels: &[u8],
    (width, height): (usize, usize),
    channels: usize,
) -> Option<Vec<u8>> {
    let needed = width.checked_mul(height)?.checked_mul(channels)?;
    if width == 0 || height == 0 || channels < RGB || pixels.len() < needed {
        return None;
    }
    let mut out = Vec::with_capacity(PLACEHOLDER_WIDTH * PLACEHOLDER_HEIGHT * RGB);
    for out_y in 0..PLACEHOLDER_HEIGHT {
        let rows = block(out_y, PLACEHOLDER_HEIGHT, height);
        for out_x in 0..PLACEHOLDER_WIDTH {
            let columns = block(out_x, PLACEHOLDER_WIDTH, width);
            out.extend(block_average(pixels, (width, channels), &rows, &columns));
        }
    }
    Some(out)
}

/// The source range that output index `index` of `out_len` covers in `len` (never empty).
fn block(index: usize, out_len: usize, len: usize) -> std::ops::Range<usize> {
    let start = (index * len / out_len).min(len - 1);
    let end = ((index + 1) * len / out_len).clamp(start + 1, len);
    start..end
}

fn block_average(
    pixels: &[u8],
    (width, channels): (usize, usize),
    rows: &std::ops::Range<usize>,
    columns: &std::ops::Range<usize>,
) -> [u8; RGB] {
    let mut sums = [0_u64; RGB];
    let mut count = 0_u64;
    for y in rows.clone() {
        for x in columns.clone() {
            let at = (y * width + x) * channels;
            for (sum, byte) in sums.iter_mut().zip(pixels.get(at..at + RGB).unwrap_or(&[])) {
                *sum += u64::from(*byte);
            }
            count += 1;
        }
    }
    sums.map(|sum| u8::try_from(sum / count.max(1)).unwrap_or(u8::MAX))
}

fn shrink(pixels: &StoredPixels) -> Option<StoredPixels> {
    let (bytes, size, channels) = match pixels {
        StoredPixels::Rgb8(buffer) => (buffer.as_bytes(), buffer.size(), RGB),
        StoredPixels::Rgba8(buffer) => (buffer.as_bytes(), buffer.size(), 4),
    };
    let width = usize::try_from(size.width).ok()?;
    let height = usize::try_from(size.height).ok()?;
    let small = box_shrink(bytes, (width, height), channels)?;
    let (out_w, out_h) = (
        u32::try_from(PLACEHOLDER_WIDTH).ok()?,
        u32::try_from(PLACEHOLDER_HEIGHT).ok()?,
    );
    Some(StoredPixels::Rgb8(
        SharedPixelBuffer::<Rgb8Pixel>::clone_from_slice(&small, out_w, out_h),
    ))
}

struct Preview {
    pixels: StoredPixels,
    bytes: usize,
    last_used: u64,
}

#[derive(Default)]
struct Previews {
    entries: HashMap<AssetKey, Preview>,
    bytes: usize,
    clock: u64,
}

impl Previews {
    fn evict_until_within(&mut self, budget: usize) {
        while self.bytes > budget {
            let oldest = self
                .entries
                .iter()
                .min_by_key(|(_, preview)| preview.last_used)
                .map(|(key, _)| key.clone());
            let Some(preview) = oldest.and_then(|key| self.entries.remove(&key)) else {
                return;
            };
            self.bytes = self.bytes.saturating_sub(preview.bytes);
        }
    }
}

/// The previews, shared by the threads that finish loads (which make them) and the UI thread.
#[derive(Clone, Default)]
pub(crate) struct PlaceholderStore(Arc<Mutex<Previews>>);

impl PlaceholderStore {
    /// Keeps a preview of `pixels` for `key` (off the UI thread: the shrink reads every pixel).
    pub(crate) fn remember(&self, key: &AssetKey, pixels: &StoredPixels) {
        let Some(small) = shrink(pixels) else {
            return;
        };
        let bytes = PLACEHOLDER_WIDTH * PLACEHOLDER_HEIGHT * RGB + key.address().len();
        let mut previews = self.lock();
        previews.clock = previews.clock.saturating_add(1);
        let preview = Preview {
            pixels: small,
            bytes,
            last_used: previews.clock,
        };
        if let Some(old) = previews.entries.insert(key.clone(), preview) {
            previews.bytes = previews.bytes.saturating_sub(old.bytes);
        }
        previews.bytes = previews.bytes.saturating_add(bytes);
        previews.evict_until_within(MAX_PLACEHOLDER_BYTES);
    }

    /// The preview of `key`, if one was kept.
    pub(crate) fn get(&self, key: &AssetKey) -> Option<StoredPixels> {
        let mut previews = self.lock();
        previews.clock = previews.clock.saturating_add(1);
        let now = previews.clock;
        previews.entries.get_mut(key).map(|preview| {
            preview.last_used = now;
            preview.pixels.clone()
        })
    }

    /// Drops every preview (the player opened).
    pub(crate) fn clear(&self) {
        let mut previews = self.lock();
        previews.entries = HashMap::new();
        previews.bytes = 0;
    }

    /// Bytes kept now.
    pub(crate) fn bytes(&self) -> usize {
        self.lock().bytes
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Previews> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[cfg(test)]
#[path = "asset_placeholders_tests.rs"]
mod tests;
