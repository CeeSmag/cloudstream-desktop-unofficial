//! The decoded pictures in memory: one buffer per address and size, shared by every view that
//! shows it (`asset_residency`).
//!
//! Memory rule: a picture stays while a view holds it (`AssetHolder`: a poster model, an icon
//! list); a view lets go by reconciling a smaller set. Pictures no view holds go to the pool, whose
//! size follows the PC tier (`MemoryBudget::image_pool_mib`; 0 on a low-end PC frees them at once).

use asset_residency::{SharedResidency, Weighed};
use poster_artwork::{ArtworkSize, DecodedArtwork, PixelFormat};
use slint::{Rgb8Pixel, Rgba8Pixel, SharedPixelBuffer};

use crate::ui_events::{IconList, PosterKind};

/// Bytes in one MiB, for the pool size in `MemoryBudget`.
const BYTES_PER_MIB: usize = 1024 * 1024;

/// Decoded image pixels kept in the store: 3-byte RGB8 for opaque artwork, 4-byte RGBA8 when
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

impl Weighed for StoredPixels {
    fn weight_bytes(&self) -> usize {
        match self {
            Self::Rgb8(buffer) => buffer.as_bytes().len(),
            Self::Rgba8(buffer) => buffer.as_bytes().len(),
        }
    }
}

/// One decoded picture: its address and the size it was decoded at (a channel logo and a poster
/// tile of the same address are different pictures).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct AssetKey {
    address: String,
    size: ArtworkSize,
}

impl AssetKey {
    pub(crate) fn new(address: &str, size: ArtworkSize) -> Self {
        Self {
            address: address.to_owned(),
            size,
        }
    }

    /// The address the picture is loaded from.
    pub(crate) fn address(&self) -> &str {
        &self.address
    }

    /// The size the picture is decoded at.
    pub(crate) fn size(&self) -> ArtworkSize {
        self.size
    }
}

/// A view that keeps pictures on screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum AssetHolder {
    Posters(PosterKind),
    Icons(IconList),
    /// The Home hero's backdrop and title logo.
    HomeHero,
    /// The open title page's poster, backdrop and title logo.
    DetailsHead,
    /// The stills of the shown episode chunk.
    Episodes,
    /// The cast portraits.
    Cast,
    /// The recommended titles.
    Recommendations,
    /// Holds pictures a test plants in the store.
    #[cfg(test)]
    TestSeed,
}

impl From<PosterKind> for AssetHolder {
    fn from(kind: PosterKind) -> Self {
        Self::Posters(kind)
    }
}

impl From<IconList> for AssetHolder {
    fn from(list: IconList) -> Self {
        Self::Icons(list)
    }
}

/// The store, shared with the threads that finish downloads.
pub(crate) type SharedAssetStore = SharedResidency<AssetKey, AssetHolder, StoredPixels>;

/// The pool size in bytes for `image_pool_mib`.
pub(crate) fn pool_bytes(image_pool_mib: u32) -> usize {
    usize::try_from(image_pool_mib)
        .unwrap_or(usize::MAX)
        .saturating_mul(BYTES_PER_MIB)
}

/// The key of a poster tile at `address` (tests only).
#[cfg(test)]
pub(crate) fn tile_key(address: &str) -> AssetKey {
    AssetKey::new(address, ArtworkSize::Tile)
}

/// The key of an icon or channel logo at `address` (tests only).
#[cfg(test)]
pub(crate) fn icon_key(address: &str) -> AssetKey {
    AssetKey::new(address, ArtworkSize::Icon)
}

/// Plants `pixels` under `key` in the pool, as if a view had shown and left it (tests only).
#[cfg(test)]
pub(crate) fn seed_pooled(store: &SharedAssetStore, key: AssetKey, pixels: StoredPixels) {
    store.with(|cache| {
        cache.reconcile(AssetHolder::TestSeed, [key.clone()]);
        cache.insert(key, pixels);
        cache.release_holder(&AssetHolder::TestSeed);
    });
}

#[cfg(test)]
#[path = "asset_store_tests.rs"]
mod tests;
