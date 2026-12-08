//! Race and behaviour tests of the poster loader with a scripted fetcher (no network).

use std::collections::HashMap;
use std::io::Cursor;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use crate::{
    ArtworkError, ArtworkFetcher, ArtworkLoader, ArtworkLoaderConfig, ArtworkRequest,
    ArtworkResult, ArtworkSize, ICON_ARTWORK_WIDTH,
};

/// Counts downloads per address; can hold every download until released.
#[derive(Default)]
struct ScriptedFetcher {
    calls: Mutex<HashMap<String, usize>>,
    order: Mutex<Vec<String>>,
    held: Mutex<bool>,
    released: Condvar,
    failing: Mutex<Vec<String>>,
    /// Serve a 720x1080 image instead of the tiny one.
    wide: bool,
}

impl ScriptedFetcher {
    fn holding() -> Self {
        let fetcher = Self::default();
        *fetcher.held.lock().expect("held") = true;
        fetcher
    }

    fn release(&self) {
        *self.held.lock().expect("held") = false;
        self.released.notify_all();
    }

    fn calls_for(&self, url: &str) -> usize {
        self.calls
            .lock()
            .expect("calls")
            .get(url)
            .copied()
            .unwrap_or(0)
    }
}

fn tiny_png() -> Vec<u8> {
    solid_png(2, 3)
}

fn solid_png(width: u32, height: u32) -> Vec<u8> {
    let image = image::RgbaImage::from_pixel(width, height, image::Rgba([1, 2, 3, 255]));
    let mut bytes = Vec::new();
    image
        .write_to(&mut Cursor::new(&mut bytes), image::ImageFormat::Png)
        .expect("encode");
    bytes
}

impl ArtworkFetcher for ScriptedFetcher {
    fn fetch(&self, url: &str, _headers: &[(String, String)]) -> Result<Vec<u8>, ArtworkError> {
        self.order.lock().expect("order").push(url.to_owned());
        *self
            .calls
            .lock()
            .expect("calls")
            .entry(url.to_owned())
            .or_default() += 1;
        let mut held = self.held.lock().expect("held");
        while *held {
            held = self.released.wait(held).expect("wait");
        }
        drop(held);
        if self
            .failing
            .lock()
            .expect("failing")
            .iter()
            .any(|bad| bad == url)
        {
            return Err(ArtworkError::Status(404));
        }
        Ok(if self.wide {
            solid_png(720, 1080)
        } else {
            tiny_png()
        })
    }
}

fn loader(fetcher: &Arc<ScriptedFetcher>, workers: usize) -> ArtworkLoader {
    let config = ArtworkLoaderConfig {
        workers,
        ..ArtworkLoaderConfig::default()
    };
    ArtworkLoader::new(Arc::clone(fetcher) as Arc<dyn ArtworkFetcher>, config)
}

/// A callback that reports into `answers`.
fn reporter(answers: &mpsc::Sender<ArtworkResult>) -> crate::ArtworkCallback {
    let answers = answers.clone();
    Box::new(move |result| answers.send(result).expect("send answer"))
}

fn wait_until(limit: Duration, condition: impl Fn() -> bool) -> bool {
    let started = Instant::now();
    while started.elapsed() < limit {
        if condition() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    condition()
}

#[test]
fn request_many_threads_overlapping_urls_each_request_answered_once_each_url_fetched_once() {
    let fetcher = Arc::new(ScriptedFetcher::default());
    let loader = Arc::new(loader(&fetcher, 4));
    let answered = Arc::new(AtomicUsize::new(0));
    let threads: Vec<_> = (0..8)
        .map(|thread| {
            let (loader, answered) = (Arc::clone(&loader), Arc::clone(&answered));
            std::thread::spawn(move || {
                for round in 0..250 {
                    let url = format!("https://img.test/{}.png", (thread + round) % 20);
                    let answered = Arc::clone(&answered);
                    loader.request(
                        &url,
                        Vec::new(),
                        Box::new(move |result| {
                            assert!(result.is_ok(), "{result:?}");
                            answered.fetch_add(1, Ordering::SeqCst);
                        }),
                    );
                }
            })
        })
        .collect();
    for thread in threads {
        thread.join().expect("requester");
    }
    assert!(wait_until(Duration::from_secs(5), || answered
        .load(Ordering::SeqCst)
        == 2000));
    for index in 0..20 {
        assert_eq!(
            fetcher.calls_for(&format!("https://img.test/{index}.png")),
            1
        );
    }
}

#[test]
fn request_same_url_while_loading_joins_the_running_download() {
    let fetcher = Arc::new(ScriptedFetcher::holding());
    let loader = loader(&fetcher, 2);
    let (answers, received) = mpsc::channel();
    loader.request("https://img.test/a.png", Vec::new(), reporter(&answers));
    assert!(wait_until(Duration::from_secs(2), || fetcher
        .calls_for("https://img.test/a.png")
        == 1));
    loader.request(
        "https://img.test/a.png",
        vec![("Referer".to_owned(), "https://site.test/".to_owned())],
        reporter(&answers),
    );
    fetcher.release();
    for _ in 0..2 {
        let result = received
            .recv_timeout(Duration::from_secs(2))
            .expect("answer");
        assert_eq!(
            result.map(|artwork| (artwork.width, artwork.height)),
            Ok((2, 3))
        );
    }
    assert_eq!(fetcher.calls_for("https://img.test/a.png"), 1);
    assert!(loader.cached("https://img.test/a.png").is_some());
}

#[test]
fn request_newest_is_served_first() {
    let fetcher = Arc::new(ScriptedFetcher::holding());
    let loader = loader(&fetcher, 1);
    let (answers, received) = mpsc::channel();
    loader.request("https://img.test/busy.png", Vec::new(), reporter(&answers));
    assert!(wait_until(Duration::from_secs(2), || fetcher
        .calls_for("https://img.test/busy.png")
        == 1));
    for name in ["old", "middle", "new"] {
        loader.request(
            &format!("https://img.test/{name}.png"),
            Vec::new(),
            reporter(&answers),
        );
    }
    fetcher.release();
    for _ in 0..4 {
        received
            .recv_timeout(Duration::from_secs(2))
            .expect("answer")
            .expect("ok");
    }
    let order = fetcher.order.lock().expect("order").clone();
    assert_eq!(
        order,
        ["busy", "new", "middle", "old"].map(|name| format!("https://img.test/{name}.png"))
    );
}

#[test]
fn request_failed_download_answers_every_waiter_and_a_lasting_failure_is_not_fetched_again() {
    let fetcher = Arc::new(ScriptedFetcher::holding());
    fetcher
        .failing
        .lock()
        .expect("failing")
        .push("https://img.test/gone.png".into());
    let loader = loader(&fetcher, 1);
    let (answers, received) = mpsc::channel();
    loader.request("https://img.test/gone.png", Vec::new(), reporter(&answers));
    loader.request("https://img.test/gone.png", Vec::new(), reporter(&answers));
    fetcher.release();
    for _ in 0..2 {
        let result = received
            .recv_timeout(Duration::from_secs(2))
            .expect("answer");
        assert_eq!(result.map(|_| ()), Err(ArtworkError::Status(404)));
    }
    assert!(loader.cached("https://img.test/gone.png").is_none());
    for _ in 0..3 {
        loader.request("https://img.test/gone.png", Vec::new(), reporter(&answers));
        let again = received
            .recv_timeout(Duration::from_secs(2))
            .expect("answer");
        assert_eq!(again.map(|_| ()), Err(ArtworkError::Status(404)));
    }
    assert_eq!(
        fetcher.calls_for("https://img.test/gone.png"),
        1,
        "a 404 is answered from memory, not downloaded on every list refresh"
    );
}

/// Fails the first download of each address with a network error, then serves the image.
struct FlakyFetcher {
    calls: AtomicUsize,
}

impl ArtworkFetcher for FlakyFetcher {
    fn fetch(&self, _url: &str, _headers: &[(String, String)]) -> Result<Vec<u8>, ArtworkError> {
        if self.calls.fetch_add(1, Ordering::SeqCst) == 0 {
            return Err(ArtworkError::Network("timed out".into()));
        }
        Ok(tiny_png())
    }
}

#[test]
fn request_after_a_failure_that_may_pass_downloads_again() {
    let fetcher = Arc::new(FlakyFetcher {
        calls: AtomicUsize::new(0),
    });
    let loader = ArtworkLoader::new(
        Arc::clone(&fetcher) as Arc<dyn ArtworkFetcher>,
        ArtworkLoaderConfig::default(),
    );
    let (answers, received) = mpsc::channel();
    loader.request("https://img.test/slow.png", Vec::new(), reporter(&answers));
    let first = received
        .recv_timeout(Duration::from_secs(2))
        .expect("answer");
    assert!(matches!(first, Err(ArtworkError::Network(_))));
    loader.request("https://img.test/slow.png", Vec::new(), reporter(&answers));
    received
        .recv_timeout(Duration::from_secs(2))
        .expect("answer")
        .expect("loaded on the second try");
    assert_eq!(fetcher.calls.load(Ordering::SeqCst), 2);
}

#[test]
fn shutdown_with_queued_and_loading_requests_answers_each_once_and_workers_end() {
    let fetcher = Arc::new(ScriptedFetcher::holding());
    let loader = loader(&fetcher, 2);
    let (answers, received) = mpsc::channel();
    for index in 0..10 {
        loader.request(
            &format!("https://img.test/{index}.png"),
            Vec::new(),
            reporter(&answers),
        );
    }
    assert!(wait_until(Duration::from_secs(2), || fetcher
        .order
        .lock()
        .expect("order")
        .len()
        == 2));
    loader.shutdown();
    fetcher.release();
    let mut count = 0;
    while let Ok(result) = received.recv_timeout(Duration::from_millis(300)) {
        assert_eq!(result.map(|_| ()), Err(ArtworkError::ShutDown));
        count += 1;
    }
    assert_eq!(count, 10, "each request answered exactly once");
    assert!(wait_until(Duration::from_secs(2), || loader.live_workers() == 0));
    loader.request("https://img.test/late.png", Vec::new(), reporter(&answers));
    let late = received
        .recv_timeout(Duration::from_secs(1))
        .expect("late answer");
    assert_eq!(late.map(|_| ()), Err(ArtworkError::ShutDown));
}

#[test]
fn request_unsupported_address_is_answered_at_once_without_download() {
    let fetcher = Arc::new(ScriptedFetcher::default());
    let loader = loader(&fetcher, 1);
    let (answers, received) = mpsc::channel();
    loader.request("data:image/png;base64,AA", Vec::new(), reporter(&answers));
    let result = received
        .recv_timeout(Duration::from_secs(1))
        .expect("answer");
    assert!(matches!(result, Err(ArtworkError::Unsupported(_))));
    assert!(fetcher.order.lock().expect("order").is_empty());
}

fn disk_folder(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("cs_art_ephem_{name}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

fn count_img_files(dir: &std::path::Path) -> usize {
    std::fs::read_dir(dir)
        .map(|entries| {
            entries
                .filter_map(Result::ok)
                .filter(|entry| {
                    entry
                        .path()
                        .extension()
                        .is_some_and(|ext| ext == "img" || ext == "px")
                })
                .count()
        })
        .unwrap_or(0)
}

#[test]
fn ephemeral_request_never_writes_disk_and_forget_memory_drops_decode() {
    let dir = disk_folder("skip");
    let fetcher = Arc::new(ScriptedFetcher::default());
    let config = ArtworkLoaderConfig {
        workers: 1,
        disk: Some(crate::DiskCache::new(&dir)),
        ..ArtworkLoaderConfig::default()
    };
    let loader = ArtworkLoader::new(Arc::clone(&fetcher) as Arc<dyn ArtworkFetcher>, config);
    let (answers, received) = mpsc::channel();
    let url = "https://img.test/details.png";
    loader.request_ephemeral(url, Vec::new(), reporter(&answers));
    received
        .recv_timeout(Duration::from_secs(2))
        .expect("answer")
        .expect("ok");
    assert_eq!(count_img_files(&dir), 0, "ephemeral must not save to disk");
    assert!(loader.cached(url).is_some());
    loader.forget_memory(url);
    assert!(loader.cached(url).is_none());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn persistent_request_writes_disk_while_ephemeral_skips_existing_file() {
    let dir = disk_folder("persist");
    let fetcher = Arc::new(ScriptedFetcher::default());
    let config = ArtworkLoaderConfig {
        workers: 1,
        disk: Some(crate::DiskCache::new(&dir)),
        ..ArtworkLoaderConfig::default()
    };
    let loader = ArtworkLoader::new(Arc::clone(&fetcher) as Arc<dyn ArtworkFetcher>, config);
    let (answers, received) = mpsc::channel();
    let url = "https://img.test/home.png";
    loader.request(url, Vec::new(), reporter(&answers));
    received
        .recv_timeout(Duration::from_secs(2))
        .expect("answer")
        .expect("ok");
    assert_eq!(count_img_files(&dir), 1);
    assert_eq!(fetcher.calls_for(url), 1);
    loader.forget_memory(url);
    // Ephemeral must not reuse the disk file; it downloads again and still leaves disk alone.
    loader.request_ephemeral(url, Vec::new(), reporter(&answers));
    received
        .recv_timeout(Duration::from_secs(2))
        .expect("answer")
        .expect("ok");
    assert_eq!(fetcher.calls_for(url), 2);
    assert_eq!(count_img_files(&dir), 1);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_tile_request_is_decoded_narrower_than_a_full_request_for_the_same_address() {
    let fetcher = Arc::new(ScriptedFetcher {
        wide: true,
        ..ScriptedFetcher::default()
    });
    let loader = loader(&fetcher, 1);
    let (tile_tx, tile_rx) = mpsc::channel();
    loader.request_sized(tile("https://img.test/a.jpg"), reporter(&tile_tx));
    let tile = tile_rx
        .recv_timeout(Duration::from_secs(5))
        .expect("tile")
        .expect("ok");
    assert_eq!((tile.width, tile.height), (240, 360));
    let (full_tx, full_rx) = mpsc::channel();
    loader.request("https://img.test/a.jpg", Vec::new(), reporter(&full_tx));
    let full = full_rx
        .recv_timeout(Duration::from_secs(5))
        .expect("full")
        .expect("ok");
    assert_eq!((full.width, full.height), (360, 540));
}

#[test]
fn a_tile_loaded_once_is_answered_from_memory_the_second_time() {
    let fetcher = Arc::new(ScriptedFetcher::default());
    let loader = loader(&fetcher, 1);
    let (tx, rx) = mpsc::channel();
    loader.request_sized(tile("https://img.test/b.jpg"), reporter(&tx));
    rx.recv_timeout(Duration::from_secs(5))
        .expect("first")
        .expect("ok");
    assert!(loader
        .cached_sized("https://img.test/b.jpg", ArtworkSize::Tile)
        .is_some());
    assert!(loader
        .cached_sized("https://img.test/b.jpg", ArtworkSize::Full)
        .is_none());
    loader.request_sized(tile("https://img.test/b.jpg"), reporter(&tx));
    rx.recv_timeout(Duration::from_secs(5))
        .expect("second")
        .expect("ok");
    assert_eq!(fetcher.calls_for("https://img.test/b.jpg"), 1);
}

#[test]
fn an_icon_is_kept_apart_from_other_sizes_and_forgotten_with_them() {
    let fetcher = Arc::new(ScriptedFetcher::default());
    let loader = loader(&fetcher, 1);
    let (tx, rx) = mpsc::channel();
    let url = "https://img.test/icon.jpg";
    let request = ArtworkRequest {
        raw_url: url,
        size: ArtworkSize::Icon,
        headers: Vec::new(),
    };
    loader.request_sized(request, reporter(&tx));
    let icon = rx
        .recv_timeout(Duration::from_secs(5))
        .expect("icon")
        .expect("ok");
    assert!(icon.width <= ICON_ARTWORK_WIDTH);
    assert!(loader.cached_sized(url, ArtworkSize::Icon).is_some());
    assert!(loader.cached_sized(url, ArtworkSize::Tile).is_none());
    loader.forget_memory(url);
    assert!(loader.cached_sized(url, ArtworkSize::Icon).is_none());
}

fn tile(raw_url: &str) -> ArtworkRequest<'_> {
    ArtworkRequest {
        raw_url,
        size: ArtworkSize::Tile,
        headers: Vec::new(),
    }
}

#[test]
fn concurrent_tile_and_hero_requests_for_same_tmdb_url_stay_isolated() {
    let fetcher = Arc::new(ScriptedFetcher {
        wide: true,
        ..ScriptedFetcher::holding()
    });
    let loader = loader(&fetcher, 2);
    let raw = "https://image.tmdb.org/t/p/original/hero.jpg";
    let (tx_tile, rx_tile) = mpsc::channel();
    let (tx_hero, rx_hero) = mpsc::channel();
    let hero_req = ArtworkRequest {
        raw_url: raw,
        size: ArtworkSize::Hero,
        headers: Vec::new(),
    };
    loader.request_sized(tile(raw), reporter(&tx_tile));
    loader.request_ephemeral_sized(hero_req, reporter(&tx_hero));
    fetcher.release();

    let tile_art = recv_ok(&rx_tile);
    let hero_art = recv_ok(&rx_hero);
    assert_eq!(tile_art.width, crate::TILE_ARTWORK_WIDTH);
    assert_eq!(
        (hero_art.width, hero_art.height),
        (480, crate::HERO_ARTWORK_HEIGHT)
    );
    assert_eq!(
        fetcher.calls_for("https://image.tmdb.org/t/p/w342/hero.jpg"),
        1
    );
    assert_eq!(
        fetcher.calls_for("https://image.tmdb.org/t/p/w1280/hero.jpg"),
        1
    );
    assert!(loader.cached_sized(raw, ArtworkSize::Hero).is_some());
    loader.forget_memory(raw);
    assert!(loader.cached_sized(raw, ArtworkSize::Hero).is_none());
    assert!(loader.cached_sized(raw, ArtworkSize::Tile).is_none());
}

fn recv_ok(rx: &mpsc::Receiver<ArtworkResult>) -> Arc<crate::DecodedArtwork> {
    rx.recv_timeout(Duration::from_secs(5))
        .expect("artwork answer")
        .expect("decoded")
}

#[test]
fn request_without_memory_cache_deduplicates_in_flight_and_skips_loader_memory() {
    let fetcher = Arc::new(ScriptedFetcher::holding());
    let loader = loader(&fetcher, 1);
    let url = "https://img.test/no-mem.png";
    let (tx, rx) = mpsc::channel();
    loader.request_without_memory_cache(tile(url), reporter(&tx));
    loader.request_without_memory_cache(tile(url), reporter(&tx));
    fetcher.release();
    for _ in 0..2 {
        assert!(rx
            .recv_timeout(Duration::from_secs(5))
            .expect("ans")
            .is_ok());
    }
    assert_eq!(fetcher.calls_for(url), 1);
    assert!(
        loader.cached_sized(url, ArtworkSize::Tile).is_none(),
        "loader must not keep a second RAM copy when caller owns the buffer"
    );
}

#[test]
fn cancel_pending_cancels_queued_jobs_and_leaves_in_flight_alone() {
    let fetcher = Arc::new(ScriptedFetcher::holding());
    let loader = loader(&fetcher, 1);
    let (tx_first, rx_first) = mpsc::channel();
    let (tx_queued, rx_queued) = mpsc::channel();
    loader.request_sized(tile("https://img.test/inflight.png"), reporter(&tx_first));
    assert!(wait_until(Duration::from_secs(2), || {
        fetcher.calls_for("https://img.test/inflight.png") == 1
    }));
    loader.request_sized(tile("https://img.test/queued1.png"), reporter(&tx_queued));
    loader.request_sized(tile("https://img.test/queued2.png"), reporter(&tx_queued));

    let cancelled = loader.cancel_pending();
    assert_eq!(cancelled, 2);
    for _ in 0..2 {
        let result = rx_queued
            .recv_timeout(Duration::from_secs(2))
            .expect("cancel");
        assert_eq!(result, Err(ArtworkError::Cancelled));
    }
    fetcher.release();
    assert!(rx_first
        .recv_timeout(Duration::from_secs(2))
        .expect("inflight")
        .is_ok());
}

fn drive_stress_worker(loader: &ArtworkLoader, answered: &Arc<AtomicUsize>, worker: usize) {
    for idx in 0..200 {
        let url = format!("https://img.test/stress-{}.png", (worker * 13 + idx) % 40);
        let done = Arc::clone(answered);
        let cb: crate::ArtworkCallback = Box::new(move |_| {
            done.fetch_add(1, Ordering::SeqCst);
        });
        if idx % 2 == 0 {
            loader.request_without_memory_cache(tile(&url), cb);
        } else {
            loader.request_sized(tile(&url), cb);
        }
        if idx % 17 == 0 {
            loader.cancel_pending();
        }
        if idx % 23 == 0 {
            loader.clear_memory();
        }
    }
}

#[test]
fn stress_concurrent_requests_cancel_pending_and_clear_memory_answer_every_request_once() {
    let fetcher = Arc::new(ScriptedFetcher::default());
    let loader = Arc::new(loader(&fetcher, 4));
    let total_requests = 4 * 200;
    let answered = Arc::new(AtomicUsize::new(0));
    let handles: Vec<_> = (0..4)
        .map(|worker| {
            let loader = Arc::clone(&loader);
            let answered = Arc::clone(&answered);
            std::thread::spawn(move || drive_stress_worker(&loader, &answered, worker))
        })
        .collect();
    for handle in handles {
        handle.join().expect("thread finished");
    }
    loader.shutdown();
    assert!(
        wait_until(Duration::from_secs(5), || {
            answered.load(Ordering::SeqCst) == total_requests
        }),
        "answered {} of {total_requests}",
        answered.load(Ordering::SeqCst)
    );
}

fn persistent_px_loader(dir: &std::path::Path, fetcher: &Arc<ScriptedFetcher>) -> ArtworkLoader {
    let config = ArtworkLoaderConfig {
        workers: 1,
        memory_budget_bytes: 0,
        disk: Some(crate::DiskCache::new(dir)),
        ephemeral_disk: None,
    };
    ArtworkLoader::new(Arc::clone(fetcher) as Arc<dyn ArtworkFetcher>, config)
}

fn load_tile(loader: &ArtworkLoader, url: &str) -> Arc<crate::DecodedArtwork> {
    let (answers, received) = mpsc::channel();
    loader.request_without_memory_cache(
        ArtworkRequest {
            raw_url: url,
            size: ArtworkSize::Tile,
            headers: Vec::new(),
        },
        reporter(&answers),
    );
    received
        .recv_timeout(Duration::from_secs(2))
        .expect("answer")
        .expect("ok")
}

#[test]
fn persistent_px_disk_hit_skips_cpu_decode_on_return() {
    let dir = disk_folder("px_fast_hit");
    let fetcher = Arc::new(ScriptedFetcher {
        wide: true,
        ..ScriptedFetcher::default()
    });
    let loader = persistent_px_loader(&dir, &fetcher);
    let url = "https://img.test/fresh.png";

    let first = load_tile(&loader, url);
    assert_eq!(fetcher.calls_for(url), 1);
    assert_eq!(loader.decode_count(), 1);
    assert_eq!(first.width, crate::TILE_ARTWORK_WIDTH);

    let second = load_tile(&loader, url);
    assert_eq!(fetcher.calls_for(url), 1);
    assert_eq!(
        loader.decode_count(),
        1,
        ".px hit must skip CPU decode/resize"
    );
    assert_eq!(*first, *second);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn legacy_img_disk_entry_decodes_once_and_upgrades_to_px() {
    let dir = disk_folder("px_legacy_upgrade");
    let disk = crate::DiskCache::new(&dir);
    let legacy_url = "https://img.test/legacy.png";
    disk.save(legacy_url, &solid_png(720, 1080));

    let fetcher = Arc::new(ScriptedFetcher::default());
    let loader = persistent_px_loader(&dir, &fetcher);

    let first = load_tile(&loader, legacy_url);
    assert_eq!(fetcher.calls_for(legacy_url), 0);
    assert_eq!(loader.decode_count(), 1);

    let second = load_tile(&loader, legacy_url);
    assert_eq!(fetcher.calls_for(legacy_url), 0);
    assert_eq!(
        loader.decode_count(),
        1,
        "upgraded legacy .img must hit .px"
    );
    assert_eq!(*first, *second);
    let _ = std::fs::remove_dir_all(&dir);
}
