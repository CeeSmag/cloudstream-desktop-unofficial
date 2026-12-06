//! Tests for Layer 3 ephemeral disk cache isolation, epoch clearing, and concurrent races.

use std::fs;
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Barrier, Condvar, Mutex};
use std::thread;
use std::time::Duration;

use image::{DynamicImage, ImageFormat, Rgba, RgbaImage};

use crate::{
    ArtworkError, ArtworkFetcher, ArtworkLoader, ArtworkLoaderConfig, ArtworkRequest, ArtworkSize,
    DiskCache, DiskCacheTier,
};

static COUNTER: AtomicU32 = AtomicU32::new(0);

struct TempDirs {
    root: PathBuf,
    persistent: PathBuf,
    ephemeral: PathBuf,
}

impl TempDirs {
    fn new(label: &str) -> Self {
        let root = std::env::temp_dir().join(format!(
            "cs_ephemeral_art_{label}_{}_{}",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::SeqCst)
        ));
        let _ = fs::remove_dir_all(&root);
        let persistent = root.join("artwork");
        let ephemeral = root.join("details_artwork");
        Self {
            root,
            persistent,
            ephemeral,
        }
    }
}

impl Drop for TempDirs {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn png_bytes() -> Vec<u8> {
    let img = RgbaImage::from_pixel(4, 4, Rgba([10, 20, 30, 255]));
    let mut out = Cursor::new(Vec::new());
    DynamicImage::ImageRgba8(img)
        .write_to(&mut out, ImageFormat::Png)
        .expect("png");
    out.into_inner()
}

fn file_count(dir: &Path) -> usize {
    fs::read_dir(dir).map_or(0, |entries| {
        entries
            .flatten()
            .filter(|entry| entry.path().is_file())
            .count()
    })
}

struct CountingFetcher {
    bytes: Vec<u8>,
    fetches: AtomicUsize,
}

impl CountingFetcher {
    fn new() -> Self {
        Self {
            bytes: png_bytes(),
            fetches: AtomicUsize::new(0),
        }
    }
}

impl ArtworkFetcher for CountingFetcher {
    fn fetch(&self, _: &str, _: &[(String, String)]) -> Result<Vec<u8>, ArtworkError> {
        self.fetches.fetch_add(1, Ordering::SeqCst);
        Ok(self.bytes.clone())
    }
}

fn build_loader(dirs: &TempDirs, fetcher: Arc<dyn ArtworkFetcher>) -> ArtworkLoader {
    ArtworkLoader::new(
        fetcher,
        ArtworkLoaderConfig {
            workers: 2,
            memory_budget_bytes: 0,
            disk: Some(DiskCache::new(&dirs.persistent)),
            ephemeral_disk: Some(DiskCache::new(&dirs.ephemeral)),
        },
    )
}

#[test]
fn ephemeral_tier_isolates_from_persistent_disk_and_wipes_cleanly() {
    let dirs = TempDirs::new("isolated");
    let fetcher = Arc::new(CountingFetcher::new());
    let loader = build_loader(&dirs, Arc::clone(&fetcher) as Arc<dyn ArtworkFetcher>);
    loader.begin_ephemeral_session();
    let scope = loader.next_scope();
    let url = "https://img.test/details-backdrop.jpg";

    let (tx, rx) = mpsc::channel();
    loader.request_scoped_ephemeral_disk(
        ArtworkRequest {
            raw_url: url,
            size: ArtworkSize::Hero,
            headers: Vec::new(),
        },
        scope,
        Box::new(move |res| {
            let _ = tx.send(res.is_ok());
        }),
    );
    assert!(rx.recv_timeout(Duration::from_secs(2)).expect("first"));
    assert_eq!(file_count(&dirs.persistent), 0, "persistent untouched");
    assert_eq!(file_count(&dirs.ephemeral), 1, "written to ephemeral");

    // Second request within the same session (e.g. Player -> Back to Details) hits ephemeral disk.
    let (tx2, rx2) = mpsc::channel();
    loader.request_scoped_ephemeral_disk(
        ArtworkRequest {
            raw_url: url,
            size: ArtworkSize::Hero,
            headers: Vec::new(),
        },
        scope,
        Box::new(move |res| {
            let _ = tx2.send(res.is_ok());
        }),
    );
    assert!(rx2.recv_timeout(Duration::from_secs(2)).expect("second"));
    assert_eq!(fetcher.fetches.load(Ordering::SeqCst), 1, "disk cache hit");

    // Clearing ephemeral cache removes everything immediately.
    loader.begin_ephemeral_clear();
    assert_eq!(loader.finish_ephemeral_clear(), 1);
    assert_eq!(file_count(&dirs.ephemeral), 0);
}

#[test]
fn finish_clear_preserves_files_of_a_newer_ephemeral_session() {
    let dirs = TempDirs::new("next_session");
    let fetcher = Arc::new(CountingFetcher::new());
    let loader = build_loader(&dirs, Arc::clone(&fetcher) as Arc<dyn ArtworkFetcher>);
    let fetch_one = |url: &str| {
        let scope = loader.next_scope();
        let (tx, rx) = mpsc::channel();
        loader.request_scoped_ephemeral_disk(
            ArtworkRequest {
                raw_url: url,
                size: ArtworkSize::Full,
                headers: Vec::new(),
            },
            scope,
            Box::new(move |res| {
                let _ = tx.send(res.is_ok());
            }),
        );
        assert!(rx.recv_timeout(Duration::from_secs(2)).expect("loaded"));
    };

    loader.begin_ephemeral_session();
    fetch_one("https://img.test/title-a.jpg");
    assert_eq!(file_count(&dirs.ephemeral), 1);

    // Title A closes (begin_clear), Title B opens immediately before Title A's clear runs.
    loader.begin_ephemeral_clear();
    loader.begin_ephemeral_session();
    fetch_one("https://img.test/title-b.jpg");
    assert_eq!(file_count(&dirs.ephemeral), 2);

    // Delayed finish_clear removes Title A's old epoch file while keeping Title B's file.
    assert_eq!(loader.finish_ephemeral_clear(), 1);
    assert_eq!(file_count(&dirs.ephemeral), 1);
    assert_eq!(file_count(&dirs.persistent), 0);
}

struct GatedFetcher {
    bytes: Vec<u8>,
    entered: Mutex<bool>,
    entered_cv: Condvar,
    release: Mutex<bool>,
    release_cv: Condvar,
}

impl GatedFetcher {
    fn new() -> Self {
        Self {
            bytes: png_bytes(),
            entered: Mutex::new(false),
            entered_cv: Condvar::new(),
            release: Mutex::new(false),
            release_cv: Condvar::new(),
        }
    }

    fn wait_entered(&self) {
        let mut guard = self.entered.lock().expect("entered");
        while !*guard {
            guard = self.entered_cv.wait(guard).expect("wait");
        }
    }

    fn unblock(&self) {
        *self.release.lock().expect("release") = true;
        self.release_cv.notify_all();
    }
}

impl ArtworkFetcher for GatedFetcher {
    fn fetch(&self, _: &str, _: &[(String, String)]) -> Result<Vec<u8>, ArtworkError> {
        *self.entered.lock().expect("entered") = true;
        self.entered_cv.notify_all();
        let mut guard = self.release.lock().expect("release");
        while !*guard {
            guard = self.release_cv.wait(guard).expect("wait");
        }
        Ok(self.bytes.clone())
    }
}

/// Deterministic interleaving: a Details worker is mid-fetch when Details exits and clears the
/// ephemeral cache; once the fetch unblocks, zero files may be written to ephemeral or persistent.
#[test]
fn deterministic_in_flight_worker_cannot_resurrect_file_after_clear() {
    let dirs = TempDirs::new("gated_race");
    let fetcher = Arc::new(GatedFetcher::new());
    let loader = build_loader(&dirs, Arc::clone(&fetcher) as Arc<dyn ArtworkFetcher>);
    loader.begin_ephemeral_session();
    let scope = loader.next_scope();
    let (tx, rx) = mpsc::channel();
    loader.request_scoped_ephemeral_disk(
        ArtworkRequest {
            raw_url: "https://img.test/slow.jpg",
            size: ArtworkSize::Full,
            headers: Vec::new(),
        },
        scope,
        Box::new(move |res| {
            let _ = tx.send(res.is_err());
        }),
    );
    fetcher.wait_entered();
    loader.cancel_scope(scope);
    loader.begin_ephemeral_clear();
    loader.finish_ephemeral_clear();
    fetcher.unblock();
    assert!(rx.recv_timeout(Duration::from_secs(2)).expect("cancelled"));
    loader.shutdown();
    assert_eq!(file_count(&dirs.ephemeral), 0);
    assert_eq!(file_count(&dirs.persistent), 0);
}

fn run_stress_worker(worker: usize, loader: Arc<ArtworkLoader>, start: Arc<Barrier>) {
    start.wait();
    for round in 0..40 {
        loader.begin_ephemeral_session();
        let scope = loader.next_scope();
        let url = format!("https://img.test/w{worker}-r{round}.jpg");
        loader.request_scoped_ephemeral_disk(
            ArtworkRequest {
                raw_url: &url,
                size: ArtworkSize::Tile,
                headers: Vec::new(),
            },
            scope,
            Box::new(|_| {}),
        );
        loader.cancel_scope(scope);
        loader.begin_ephemeral_clear();
        loader.finish_ephemeral_clear();
    }
}

/// Multi-thread stress race: concurrent Details open/load/cancel/clear cycles leave zero files
/// once the final clear completes, and never write to persistent `<data>/artwork/`.
#[test]
fn stress_concurrent_ephemeral_loads_and_clears_stay_clean() {
    let dirs = TempDirs::new("stress");
    let fetcher = Arc::new(CountingFetcher::new());
    let loader = Arc::new(build_loader(
        &dirs,
        Arc::clone(&fetcher) as Arc<dyn ArtworkFetcher>,
    ));
    let start = Arc::new(Barrier::new(4));
    let threads: Vec<_> = (0..4)
        .map(|worker| {
            let (loader, start) = (Arc::clone(&loader), Arc::clone(&start));
            thread::spawn(move || run_stress_worker(worker, loader, start))
        })
        .collect();
    for handle in threads {
        handle.join().expect("worker panicked");
    }
    loader.clear_ephemeral_cache();
    loader.shutdown();
    assert_eq!(file_count(&dirs.ephemeral), 0);
    assert_eq!(file_count(&dirs.persistent), 0);
    assert_eq!(
        DiskCacheTier::Ephemeral.merge(DiskCacheTier::Persistent),
        DiskCacheTier::Persistent
    );
}
