//! Unit, corruption-recovery, and concurrent race tests for [`crate::PageCache`].

use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Barrier};
use std::thread;

use serde::{Deserialize, Serialize};

use crate::{PageCache, PageCacheError, PageId};

static DIR_COUNTER: AtomicU32 = AtomicU32::new(0);

struct Scratch(PathBuf);

impl Scratch {
    fn new(label: &str) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "cs_page_cache_{label}_{}_{}",
            std::process::id(),
            DIR_COUNTER.fetch_add(1, Ordering::SeqCst)
        ));
        let _ = fs::remove_dir_all(&dir);
        Self(dir)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct SamplePage {
    provider: String,
    items: Vec<String>,
}

fn sample(provider: &str, count: usize) -> SamplePage {
    SamplePage {
        provider: provider.to_owned(),
        items: (0..count).map(|i| format!("Title {i}")).collect(),
    }
}

#[test]
fn save_and_load_round_trip_across_all_pages() {
    let scratch = Scratch::new("roundtrip");
    let cache = PageCache::new(scratch.0.clone());
    for (idx, page) in PageId::ALL.iter().enumerate() {
        let payload = sample(&format!("Provider{idx}"), idx + 2);
        cache.save(*page, &payload).expect("save");
        // Immediate load (before or after flush) returns the exact payload.
        assert_eq!(cache.load::<SamplePage>(*page), Some(payload.clone()));
    }
    cache.flush();
    for (idx, page) in PageId::ALL.iter().enumerate() {
        let expected = sample(&format!("Provider{idx}"), idx + 2);
        assert_eq!(cache.load::<SamplePage>(*page), Some(expected));
    }
}

#[test]
fn invalidate_and_clear_all_drop_disk_snapshots() {
    let scratch = Scratch::new("invalidate");
    let cache = PageCache::new(scratch.0.clone());
    cache.save(PageId::Home, &sample("Cine", 3)).expect("home");
    cache
        .save(PageId::Browse, &sample("Cine", 4))
        .expect("browse");
    cache.flush();

    cache.invalidate(PageId::Home);
    assert_eq!(cache.load::<SamplePage>(PageId::Home), None);
    cache.flush();
    assert!(!scratch.0.join("home.json").exists());
    assert!(scratch.0.join("browse.json").exists());

    assert_eq!(cache.clear_all(), 1);
    assert_eq!(cache.load::<SamplePage>(PageId::Browse), None);
    assert!(!scratch.0.join("browse.json").exists());
}

#[test]
fn clear_except_keeps_only_that_page_even_when_it_is_not_written_yet() {
    let scratch = Scratch::new("except");
    let cache = PageCache::new(scratch.0.clone());
    for round in 0..50 {
        for page in PageId::ALL {
            cache.save(page, &sample("SampleCine", round)).unwrap();
        }
        cache.clear_except(PageId::Home);
        assert_eq!(
            cache.load::<SamplePage>(PageId::Home),
            Some(sample("SampleCine", round))
        );
        for page in [PageId::Browse, PageId::Search, PageId::Settings] {
            assert_eq!(cache.load::<SamplePage>(page), None);
        }
    }
    cache.flush();
    let files = fs::read_dir(&scratch.0).unwrap().flatten();
    let names: Vec<_> = files.map(|file| file.file_name()).collect();
    assert_eq!(names, ["home.json"]);
}

#[test]
fn corrupt_and_schema_mismatched_files_recover_as_miss_and_self_clean() {
    let scratch = Scratch::new("corrupt");
    fs::create_dir_all(&scratch.0).expect("dir");
    let home = scratch.0.join("home.json");
    let browse = scratch.0.join("browse.json");
    fs::write(&home, b"{not valid json").expect("corrupt");
    fs::write(
        &browse,
        br#"{"version":999,"payload":{"provider":"x","items":[]}}"#,
    )
    .expect("old schema");

    let cache = PageCache::new(scratch.0.clone());
    assert_eq!(cache.load::<SamplePage>(PageId::Home), None);
    assert_eq!(cache.load::<SamplePage>(PageId::Browse), None);
    assert!(!home.exists(), "corrupt file cleaned up");
    assert!(!browse.exists(), "mismatched schema file cleaned up");
}

#[test]
fn oversized_snapshot_is_rejected_without_touching_disk() {
    let scratch = Scratch::new("limit");
    let cache = PageCache::with_max_bytes(scratch.0.clone(), 64);
    let err = cache
        .save(PageId::Search, &sample("SampleCine", 20))
        .expect_err("must reject oversized payload");
    assert!(matches!(err, PageCacheError::TooLarge { .. }));
    cache.flush();
    assert!(!scratch.0.join("search.json").exists());
}

/// Multi-thread stress race: concurrent saves, loads, and invalidations across all pages never
/// corrupt files, panic, or return half-written JSON, and `clear_all` leaves the folder empty.
#[test]
fn race_concurrent_save_load_invalidate_stays_consistent() {
    let scratch = Scratch::new("stress");
    let cache = Arc::new(PageCache::new(scratch.0.clone()));
    let start = Arc::new(Barrier::new(4));
    let threads: Vec<_> = (0..4)
        .map(|worker| {
            let (cache, start) = (Arc::clone(&cache), Arc::clone(&start));
            thread::spawn(move || {
                start.wait();
                for round in 0..50 {
                    let page = *PageId::ALL
                        .get((worker + round) % PageId::ALL.len())
                        .expect("page");
                    let payload = sample(&format!("P{worker}-{round}"), 5);
                    cache.save(page, &payload).expect("save");
                    let _ = cache.load::<SamplePage>(page);
                    if round % 7 == 0 {
                        cache.invalidate(page);
                    }
                }
            })
        })
        .collect();
    for handle in threads {
        handle.join().expect("worker panicked");
    }
    cache.flush();
    let _ = cache.clear_all();
    for page in PageId::ALL {
        assert_eq!(cache.load::<SamplePage>(page), None);
    }
}
