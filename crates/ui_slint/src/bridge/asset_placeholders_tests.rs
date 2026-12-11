//! The preview shrink on known pixel blocks, the byte bound, and a race test of the shared store.

use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use slint::{Rgb8Pixel, Rgba8Pixel, SharedPixelBuffer};

use super::*;
use crate::bridge::asset_store::tile_key;

const PREVIEW_BYTES: usize = PLACEHOLDER_WIDTH * PLACEHOLDER_HEIGHT * RGB;

fn tile(width: u32, height: u32, rgb: [u8; 3]) -> StoredPixels {
    let pixels: Vec<u8> = (0..width * height).flat_map(|_| rgb).collect();
    StoredPixels::Rgb8(SharedPixelBuffer::<Rgb8Pixel>::clone_from_slice(
        &pixels, width, height,
    ))
}

fn bytes_of(pixels: &StoredPixels) -> Vec<u8> {
    match pixels {
        StoredPixels::Rgb8(buffer) => buffer.as_bytes().to_vec(),
        StoredPixels::Rgba8(buffer) => buffer.as_bytes().to_vec(),
    }
}

impl PlaceholderStore {
    /// Recounts the bytes from scratch: they must equal the running total and stay in bounds.
    fn check_invariants(&self) {
        let previews = self.lock();
        let recount: usize = previews.entries.values().map(|preview| preview.bytes).sum();
        assert_eq!(recount, previews.bytes);
        assert!(previews.bytes <= MAX_PLACEHOLDER_BYTES);
    }

    fn len(&self) -> usize {
        self.lock().entries.len()
    }
}

#[test]
fn a_solid_tile_shrinks_to_the_same_colour() {
    let small = box_shrink(&[7, 8, 9].repeat(32 * 48), (32, 48), 3).expect("shrunk");
    assert_eq!(small.len(), PREVIEW_BYTES);
    assert!(small.chunks(3).all(|pixel| pixel == [7, 8, 9]));
}

#[test]
fn each_preview_pixel_is_the_average_of_its_block() {
    // 32x48: every preview pixel covers a 2x2 block; the left column of each block is 0 and the
    // right one 200, so every average is 100.
    let pixels: Vec<u8> = (0..48)
        .flat_map(|_| (0..32).flat_map(|x| if x % 2 == 0 { [0; 3] } else { [200; 3] }))
        .collect();
    let small = box_shrink(&pixels, (32, 48), 3).expect("shrunk");
    assert!(small.iter().all(|byte| *byte == 100));
}

#[test]
fn transparency_is_dropped_and_a_picture_smaller_than_the_preview_is_stretched() {
    let pixels = [10, 20, 30, 0, 50, 60, 70, 255];
    let small = box_shrink(&pixels, (2, 1), 4).expect("shrunk");
    assert_eq!(small.len(), PREVIEW_BYTES);
    assert_eq!(small.get(..3), Some(&[10, 20, 30][..]));
    assert_eq!(small.get(PREVIEW_BYTES - 3..), Some(&[50, 60, 70][..]));
}

#[test]
fn an_empty_or_short_buffer_gives_no_preview() {
    assert_eq!(box_shrink(&[], (0, 0), 3), None);
    assert_eq!(box_shrink(&[1, 2, 3], (2, 2), 3), None);
    assert_eq!(
        box_shrink(&[1, 2], (1, 1), 2),
        None,
        "fewer than three channels"
    );
    assert_eq!(
        box_shrink(&[1, 2, 3], (usize::MAX, 2), 3),
        None,
        "size overflows"
    );
}

#[test]
fn a_remembered_preview_comes_back_small_and_rgb() {
    let store = PlaceholderStore::default();
    let rgba = StoredPixels::Rgba8(SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(
        &[1, 2, 3, 4].repeat(240 * 360),
        240,
        360,
    ));
    store.remember(&tile_key("https://img.test/a.jpg"), &rgba);
    let preview = store
        .get(&tile_key("https://img.test/a.jpg"))
        .expect("kept");
    assert!(matches!(preview, StoredPixels::Rgb8(_)));
    assert!(bytes_of(&preview).chunks(3).all(|pixel| pixel == [1, 2, 3]));
    assert!(!is_full_picture(&preview.to_image()));
    assert!(is_full_picture(&rgba.to_image()));
    assert_eq!(
        store.get(&tile_key("https://img.test/b.jpg")).map(|_| ()),
        None
    );
}

#[test]
fn the_byte_bound_drops_the_least_recently_used_first() {
    let store = PlaceholderStore::default();
    let picture = tile(24, 36, [5, 5, 5]);
    let key = |index: usize| tile_key(&format!("https://img.test/{index:06}.jpg"));
    let per_preview = PREVIEW_BYTES + key(0).address().len();
    let fits = MAX_PLACEHOLDER_BYTES / per_preview;
    for index in 0..fits {
        store.remember(&key(index), &picture);
    }
    assert_eq!(store.len(), fits);
    let _ = store.get(&key(0)); // used: now the newest
    store.remember(&key(fits), &picture);
    assert_eq!(store.len(), fits);
    assert!(store.get(&key(0)).is_some(), "recently used stays");
    assert!(
        store.get(&key(1)).is_none(),
        "least recently used went first"
    );
    store.check_invariants();
}

#[test]
fn remembering_again_replaces_and_clear_frees_everything() {
    let store = PlaceholderStore::default();
    let key = tile_key("https://img.test/a.jpg");
    store.remember(&key, &tile(24, 36, [1, 1, 1]));
    let once = store.bytes();
    store.remember(&key, &tile(24, 36, [9, 9, 9]));
    assert_eq!(store.bytes(), once);
    let preview = store.get(&key).expect("kept");
    assert_eq!(bytes_of(&preview).first(), Some(&9));
    store.clear();
    assert_eq!(store.bytes(), 0);
    assert!(store.get(&key).is_none());
    store.check_invariants();
}

/// Loader threads remember previews of a few shared addresses while others read them and the UI
/// thread clears them (the player opening): the byte total stays exact and within its bound.
#[test]
fn concurrent_remembers_reads_and_clears_keep_the_byte_total_exact() {
    let store = PlaceholderStore::default();
    let picture = Arc::new(tile(48, 72, [3, 3, 3]));
    let deadline = Instant::now() + Duration::from_secs(10);
    let workers: Vec<_> = (0..8_usize)
        .map(|thread_index| {
            let (store, picture) = (store.clone(), Arc::clone(&picture));
            thread::spawn(move || {
                for round in 0..400_usize {
                    let key = tile_key(&format!(
                        "https://img.test/{}.jpg",
                        (round + thread_index) % 12
                    ));
                    match (round + thread_index) % 5 {
                        0 => store.clear(),
                        1 | 2 => store.remember(&key, &picture),
                        _ => {
                            let _ = store.get(&key);
                        }
                    }
                    store.check_invariants();
                }
            })
        })
        .collect();
    for worker in workers {
        while !worker.is_finished() {
            assert!(Instant::now() < deadline, "placeholder store deadlocked");
            thread::yield_now();
        }
        worker.join().expect("worker");
    }
    store.check_invariants();
    assert!(store.len() <= 12);
}
