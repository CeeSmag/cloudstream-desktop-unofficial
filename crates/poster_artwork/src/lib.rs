//! Poster artwork for the UI: address clean-up, download, shrink, memory and disk caches.
#![forbid(unsafe_code)]

mod artwork_address;
mod artwork_decode;
mod artwork_disk_cache;
mod artwork_ephemeral_cache;
#[cfg(test)]
mod artwork_ephemeral_cache_tests;
mod artwork_error;
mod artwork_failures;
mod artwork_fetcher;
mod artwork_load;
mod artwork_loader;
#[cfg(test)]
mod artwork_loader_tests;
mod artwork_memory_cache;
mod artwork_pixel_cache;
mod artwork_queue;
#[cfg(test)]
mod artwork_scope_tests;

pub use artwork_address::{poster_address, poster_address_for};
pub use artwork_decode::{
    decode_artwork, decode_artwork_bounds, decode_artwork_to, ArtworkSize, DecodedArtwork,
    PixelFormat, AVATAR_ARTWORK_HEIGHT, AVATAR_ARTWORK_WIDTH, EPISODE_THUMB_HEIGHT,
    EPISODE_THUMB_WIDTH, HERO_ARTWORK_HEIGHT, HERO_ARTWORK_WIDTH, ICON_ARTWORK_HEIGHT,
    ICON_ARTWORK_WIDTH, LOGO_ARTWORK_HEIGHT, LOGO_ARTWORK_WIDTH, MAX_ARTWORK_HEIGHT,
    MAX_ARTWORK_WIDTH, MAX_DECODE_ALLOC_BYTES, TILE_ARTWORK_HEIGHT, TILE_ARTWORK_WIDTH,
};
pub use artwork_disk_cache::DiskCache;
pub use artwork_ephemeral_cache::DiskCacheTier;
pub use artwork_error::ArtworkError;
pub use artwork_fetcher::{ArtworkFetcher, ArtworkHeaders, UreqArtworkFetcher, MAX_IMAGE_BYTES};
pub use artwork_loader::{
    ArtworkCallback, ArtworkLoader, ArtworkLoaderConfig, ArtworkRequest, ArtworkResult,
    DEFAULT_MEMORY_BUDGET_BYTES, DEFAULT_WORKERS,
};
pub use artwork_queue::ArtworkScope;
