use asset_residency::Weighed;
use poster_artwork::{ArtworkSize, DecodedArtwork, PixelFormat};
use slint::{Rgb8Pixel, Rgba8Pixel, SharedPixelBuffer};

use super::{pool_bytes, seed_pooled, AssetHolder, AssetKey, SharedAssetStore, StoredPixels};
use crate::ui_events::{IconList, PosterKind};

/// 5x5 RGBA pixels = 100 bytes.
fn hundred() -> StoredPixels {
    StoredPixels::Rgba8(SharedPixelBuffer::<Rgba8Pixel>::new(5, 5))
}

fn tile(address: &str) -> AssetKey {
    AssetKey::new(address, ArtworkSize::Tile)
}

#[test]
fn an_address_shown_by_two_views_shares_one_buffer() {
    let store = SharedAssetStore::new(0);
    let shelf = AssetHolder::from(PosterKind::Shelf);
    let browse = AssetHolder::from(PosterKind::Browse);
    let (first, second) = store.with(|cache| {
        cache.reconcile(shelf, [tile("a")]);
        cache.reconcile(browse, [tile("a")]);
        let first = cache.insert(tile("a"), hundred()).expect("held");
        let second = cache.insert(tile("a"), hundred()).expect("held");
        (first, second)
    });
    assert!(std::ptr::eq(first.as_ptr(), second.as_ptr()));
    assert_eq!(store.with(|cache| cache.stored_bytes()), 100);
}

#[test]
fn a_logo_and_a_tile_of_the_same_address_are_different_pictures() {
    assert_ne!(
        AssetKey::new("https://img.test/a.png", ArtworkSize::Icon),
        tile("https://img.test/a.png")
    );
}

#[test]
fn rgb8_buffers_weigh_three_bytes_per_pixel_and_rgba8_four() {
    let rgb = StoredPixels::Rgb8(SharedPixelBuffer::<Rgb8Pixel>::new(10, 10));
    assert_eq!(rgb.weight_bytes(), 300);
    assert_eq!(hundred().weight_bytes(), 100);
}

#[test]
fn from_artwork_keeps_the_pixel_format_and_size() {
    let artwork = DecodedArtwork {
        width: 2,
        height: 1,
        pixels: vec![1, 2, 3, 4, 5, 6],
        format: PixelFormat::Rgb8,
    };
    let pixels = StoredPixels::from_artwork(&artwork);
    assert!(matches!(pixels, StoredPixels::Rgb8(_)));
    assert_eq!(pixels.weight_bytes(), 6);
    assert_eq!(pixels.to_image().size().width, 2);
}

#[test]
fn the_pool_size_is_given_in_mib() {
    assert_eq!(pool_bytes(0), 0);
    assert_eq!(pool_bytes(32), 32 * 1024 * 1024);
}

#[test]
fn a_seeded_picture_waits_in_the_pool_held_by_nobody() {
    let store = SharedAssetStore::new(1_000);
    seed_pooled(&store, tile("a"), hundred());
    store.with(|cache| {
        assert_eq!(cache.pooled_bytes(), 100);
        assert!(!cache.is_held(&tile("a")));
        assert!(!cache.is_held_by(&AssetHolder::from(IconList::Catalog), &tile("a")));
    });
}
