//! Downloaded and pre-decoded poster files kept on disk, so Home fills at once on return or next start.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime};

use core_model::stable_key;

use crate::artwork_pixel_cache::{
    decode_cached_pixels, encode_cached_pixels, MAX_PIXEL_CACHE_BYTES,
};
use crate::DecodedArtwork;

/// Posters older than this are downloaded again (artwork rarely changes, addresses do).
const MAX_AGE: Duration = Duration::from_secs(14 * 24 * 60 * 60);
/// The folder is trimmed, oldest first, to this size.
const MAX_FOLDER_BYTES: u64 = 256 * 1024 * 1024;
/// Monotonic suffix so concurrent saves to the same cache key never share a temp file path.
static TEMP_SEQ: AtomicU64 = AtomicU64::new(0);

/// A folder of downloaded poster files named by a hash of their address.
#[derive(Debug, Clone)]
pub struct DiskCache {
    dir: PathBuf,
}

impl DiskCache {
    /// A cache in `dir` (created on the first save).
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self { dir: dir.into() }
    }

    /// Directory backing this disk cache.
    pub(crate) fn dir(&self) -> &Path {
        &self.dir
    }

    fn file_for(&self, url: &str) -> PathBuf {
        self.dir.join(format!("{}.img", stable_key(url)))
    }

    fn pixel_file_for(&self, key: &str) -> PathBuf {
        self.dir.join(format!("{}.px", stable_key(key)))
    }

    /// The saved compressed bytes of `url`, unless missing or too old.
    pub(crate) fn load(&self, url: &str) -> Option<Vec<u8>> {
        read_fresh_file(&self.file_for(url), None)
    }

    /// Saves compressed bytes of `url` (used by legacy `.img` compatibility tests).
    #[cfg(test)]
    pub(crate) fn save(&self, url: &str, bytes: &[u8]) {
        write_atomic(&self.dir, &self.file_for(url), bytes);
    }

    /// Loads a pre-decoded `.px` thumbnail for `key` if fresh, valid, and within bounds.
    pub(crate) fn load_decoded(
        &self,
        key: &str,
        max_width: u32,
        max_height: u32,
    ) -> Option<DecodedArtwork> {
        let bytes = read_fresh_file(
            &self.pixel_file_for(key),
            Some(MAX_PIXEL_CACHE_BYTES as u64),
        )?;
        decode_cached_pixels(&bytes, max_width, max_height)
    }

    /// Saves a pre-decoded `.px` thumbnail for `key` atomically so returning to Home skips CPU decode/resize.
    pub(crate) fn save_decoded(&self, key: &str, artwork: &DecodedArtwork) {
        let Some(bytes) = encode_cached_pixels(artwork) else {
            return;
        };
        write_atomic(&self.dir, &self.pixel_file_for(key), &bytes);
    }

    /// Removes files older than the limit, then the oldest until the folder fits; returns how many.
    pub fn prune(&self) -> usize {
        let mut files = list_files(&self.dir);
        files.sort_by_key(|file| std::cmp::Reverse(file.modified));
        let mut kept_bytes = 0u64;
        let mut removed = 0;
        for file in files {
            let too_old = file.modified.elapsed().is_ok_and(|age| age > MAX_AGE);
            if too_old || kept_bytes + file.bytes > MAX_FOLDER_BYTES {
                if std::fs::remove_file(&file.path).is_ok() {
                    removed += 1;
                }
            } else {
                kept_bytes += file.bytes;
            }
        }
        removed
    }
}

fn read_fresh_file(path: &Path, max_bytes: Option<u64>) -> Option<Vec<u8>> {
    let meta = std::fs::metadata(path).ok()?;
    if let Some(limit) = max_bytes {
        if meta.len() > limit {
            return None;
        }
    }
    let age = meta.modified().ok()?.elapsed().ok()?;
    if age > MAX_AGE {
        return None;
    }
    std::fs::read(path).ok()
}

fn write_atomic(dir: &Path, target: &Path, bytes: &[u8]) {
    let seq = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let partial = target.with_extension(format!("{}.{seq}.tmp", std::process::id()));
    let written = std::fs::create_dir_all(dir)
        .and_then(|()| std::fs::write(&partial, bytes))
        .and_then(|()| std::fs::rename(&partial, target));
    if let Err(error) = written {
        tracing::debug!(%error, "a poster was not saved to disk; it is downloaded again next time");
        let _ignored = std::fs::remove_file(&partial);
    }
}

struct CachedFile {
    path: PathBuf,
    modified: SystemTime,
    bytes: u64,
}

fn list_files(dir: &Path) -> Vec<CachedFile> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    entries
        .flatten()
        .filter_map(|entry| {
            let path = entry.path();
            if path.extension().is_some_and(|ext| ext == "tmp") {
                return None;
            }
            let meta = entry.metadata().ok()?;
            Some(CachedFile {
                path,
                modified: meta.modified().ok()?,
                bytes: meta.len(),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("cs_artwork_{name}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn save_then_load_returns_the_same_bytes() {
        let dir = folder("roundtrip");
        let cache = DiskCache::new(&dir);
        assert_eq!(cache.load("https://a.test/p.jpg"), None);
        cache.save("https://a.test/p.jpg", b"poster");
        assert_eq!(cache.load("https://a.test/p.jpg"), Some(b"poster".to_vec()));
        assert_eq!(cache.load("https://a.test/other.jpg"), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn prune_keeps_fresh_small_folder() {
        let dir = folder("prune");
        let cache = DiskCache::new(&dir);
        cache.save("https://a.test/1.jpg", b"one");
        cache.save("https://a.test/2.jpg", b"two");
        assert_eq!(cache.prune(), 0);
        assert!(cache.load("https://a.test/1.jpg").is_some());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn save_decoded_then_load_decoded_round_trips_and_rejects_corrupt_files() {
        let dir = folder("px_roundtrip");
        let cache = DiskCache::new(&dir);
        let artwork = DecodedArtwork {
            width: 4,
            height: 3,
            format: crate::PixelFormat::Rgb8,
            pixels: (0..36).collect(),
        };
        let key = "tile|https://a.test/p.jpg";
        assert_eq!(cache.load_decoded(key, 240, 360), None);
        cache.save_decoded(key, &artwork);
        assert_eq!(cache.load_decoded(key, 240, 360), Some(artwork));
        assert_eq!(cache.load_decoded(key, 2, 360), None);

        std::fs::write(cache.pixel_file_for(key), b"corrupt").expect("corrupt write");
        assert_eq!(cache.load_decoded(key, 240, 360), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn concurrent_save_load_and_prune_on_same_px_key_never_corrupts_or_leaks_temps() {
        let dir = folder("px_race");
        let cache = DiskCache::new(&dir);
        let key = "tile|https://a.test/race.jpg";
        let sample_a = DecodedArtwork {
            width: 8,
            height: 8,
            format: crate::PixelFormat::Rgb8,
            pixels: vec![42; 8 * 8 * 3],
        };
        let sample_b = DecodedArtwork {
            width: 8,
            height: 8,
            format: crate::PixelFormat::Rgba8,
            pixels: vec![99; 8 * 8 * 4],
        };
        let barrier = std::sync::Arc::new(std::sync::Barrier::new(8));
        let handles: Vec<_> = (0..8)
            .map(|tid| {
                let cache = cache.clone();
                let barrier = std::sync::Arc::clone(&barrier);
                let art = if tid % 2 == 0 {
                    sample_a.clone()
                } else {
                    sample_b.clone()
                };
                std::thread::spawn(move || {
                    barrier.wait();
                    for round in 0..40 {
                        cache.save_decoded(key, &art);
                        if let Some(loaded) = cache.load_decoded(key, 240, 360) {
                            assert!(loaded == art || loaded.width == 8);
                        }
                        if round % 10 == 0 {
                            let _ = cache.prune();
                        }
                    }
                })
            })
            .collect();
        for handle in handles {
            handle.join().expect("race worker finished");
        }
        let loaded = cache.load_decoded(key, 240, 360).expect("final valid px");
        assert!(loaded == sample_a || loaded == sample_b);
        let temp_count = std::fs::read_dir(&dir)
            .expect("read dir")
            .filter_map(Result::ok)
            .filter(|e| e.path().extension().is_some_and(|ext| ext == "tmp"))
            .count();
        assert_eq!(temp_count, 0, "no temp files left behind");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
