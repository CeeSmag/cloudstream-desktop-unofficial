//! The plugin lists while several threads read, replace and show them.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use core_model::PluginListing;

use super::*;

const JOIN_LIMIT: Duration = Duration::from_secs(20);

fn plugin(name: &str, version: i64) -> PluginListing {
    PluginListing {
        internal_name: name.to_owned(),
        version,
        ..PluginListing::default()
    }
}

/// A reading of the repository `url` asked for and answered at these numbers.
fn reading(
    url: &str,
    (asked_at, read_at): (u64, u64),
    plugins: Vec<PluginListing>,
) -> IndexedRepository {
    IndexedRepository {
        url: url.to_owned(),
        name: url.to_owned(),
        icon_url: None,
        plugins,
        refused: Vec::new(),
        is_complete: true,
        asked_at,
        read_at,
    }
}

/// `ExampleTube` at `version`, read from the repository `a` from now on until now.
fn read_now(catalog: &PluginCatalog, version: i64) -> IndexedRepository {
    let asked_at = catalog.next_number();
    let read_at = catalog.next_number();
    reading(
        "a",
        (asked_at, read_at),
        vec![plugin("ExampleTube", version)],
    )
}

/// A catalog that holds the repository `a`, with `ExampleTube` at `version`, and `b`.
fn catalog_at(version: i64) -> PluginCatalog {
    let catalog = PluginCatalog::default();
    let began = catalog.next_number();
    let a = read_now(&catalog, version);
    let b = reading("b", (a.asked_at, a.read_at), vec![plugin("SampleCine", 1)]);
    assert!(catalog.keep_all(began, Arc::new(PluginIndex::new(vec![a, b]))));
    catalog
}

fn versions(catalog: &PluginCatalog) -> Vec<(String, i64)> {
    let index = catalog.index().expect("read");
    let hits = index.all().into_iter();
    hits.map(|hit| (hit.plugin.internal_name, hit.plugin.version))
        .collect()
}

fn tube_version(catalog: &PluginCatalog) -> Option<i64> {
    let hits = catalog.index()?.all();
    let tube = hits
        .into_iter()
        .find(|hit| hit.plugin.internal_name == "ExampleTube")?;
    Some(tube.plugin.version)
}

#[test]
fn keep_one_replaces_only_its_own_repository() {
    let catalog = catalog_at(1);
    catalog.keep_one(&read_now(&catalog, 2));
    let expected = [("ExampleTube".to_owned(), 2), ("SampleCine".to_owned(), 1)];
    assert_eq!(versions(&catalog), expected);
}

#[test]
fn keep_one_of_a_repository_that_is_not_there_adds_nothing() {
    let catalog = catalog_at(1);
    let (asked_at, read_at) = (catalog.next_number(), catalog.next_number());
    catalog.keep_one(&reading("removed", (asked_at, read_at), Vec::new()));
    assert_eq!(versions(&catalog).len(), 2);
}

/// The slow answer to an earlier question arrives after the quick one to a later question.
#[test]
fn keep_one_a_slow_older_reading_never_replaces_a_newer_one() {
    let catalog = catalog_at(1);
    let slow_asked_at = catalog.next_number();
    catalog.keep_one(&read_now(&catalog, 3));
    let slow = reading(
        "a",
        (slow_asked_at, catalog.next_number()),
        vec![plugin("ExampleTube", 2)],
    );
    catalog.keep_one(&slow);
    assert_eq!(tube_version(&catalog), Some(3));
}

#[test]
fn keep_all_begun_before_a_newer_reading_is_not_kept() {
    let catalog = PluginCatalog::default();
    let began = catalog.next_number();
    let old = read_now(&catalog, 1);
    catalog.keep_one(&read_now(&catalog, 2));
    assert!(!catalog.keep_all(began, Arc::new(PluginIndex::new(vec![old]))));
    assert!(catalog.index().is_none(), "read again when next needed");
}

#[test]
fn keep_all_begun_before_the_repositories_changed_is_not_kept() {
    let catalog = catalog_at(1);
    let began = catalog.next_number();
    let old = read_now(&catalog, 1);
    catalog.forget();
    assert!(!catalog.keep_all(began, Arc::new(PluginIndex::new(vec![old]))));
    assert!(catalog.index().is_none());
}

#[test]
fn a_reading_that_missed_a_list_keeps_the_plugins_it_could_not_see() {
    let catalog = PluginCatalog::default();
    let began = catalog.next_number();
    let numbers = (catalog.next_number(), catalog.next_number());
    let whole = reading(
        "a",
        numbers,
        vec![plugin("ExampleTube", 1), plugin("SampleLive", 1)],
    );
    assert!(catalog.keep_all(began, Arc::new(PluginIndex::new(vec![whole]))));
    let part = IndexedRepository {
        is_complete: false,
        ..read_now(&catalog, 2)
    };
    catalog.keep_one(&part);
    let expected = [("ExampleTube".to_owned(), 2), ("SampleLive".to_owned(), 1)];
    assert_eq!(versions(&catalog), expected);
}

/// Runs `jobs` side by side; one that does not end in time counts as a deadlock.
fn run_all(jobs: Vec<Box<dyn FnOnce() + Send>>) {
    let (done, ended) = mpsc::channel();
    let count = jobs.len();
    for job in jobs {
        let done = done.clone();
        thread::spawn(move || {
            job();
            let _ = done.send(());
        });
    }
    for _ in 0..count {
        ended
            .recv_timeout(JOIN_LIMIT)
            .expect("every thread ends, and none failed");
    }
}

/// The list as the site serves it: only ever a higher version. What is asked for later is never
/// older, but its answer may overtake another or come in late.
fn read_site(catalog: &PluginCatalog, site: &Mutex<i64>, turn: u64) -> IndexedRepository {
    let asked_at = catalog.next_number();
    let version = *site.lock().expect("site");
    if turn.is_multiple_of(3) {
        thread::yield_now();
    }
    let read_at = catalog.next_number();
    reading(
        "a",
        (asked_at, read_at),
        vec![plugin("ExampleTube", version)],
    )
}

/// Stress: single readings, readings of everything, changes of the repositories and an author who
/// keeps publishing, while others look. Whoever looks must never see the list go back to an older
/// version.
#[test]
fn the_list_never_goes_back_while_it_is_replaced_and_read() {
    const ROUNDS: u64 = 3_000;
    let catalog = Arc::new(catalog_at(1));
    let site = Arc::new(Mutex::new(1_i64));
    let is_over = Arc::new(AtomicBool::new(false));

    let refresher = |delay: u64| -> Box<dyn FnOnce() + Send> {
        let (catalog, site) = (Arc::clone(&catalog), Arc::clone(&site));
        Box::new(move || {
            for turn in 0..ROUNDS {
                *site.lock().expect("site") += 1;
                let fresh = read_site(&catalog, &site, turn + delay);
                catalog.keep_one(&fresh);
            }
        })
    };
    let rebuilder = |forgets: bool| -> Box<dyn FnOnce() + Send> {
        let (catalog, site) = (Arc::clone(&catalog), Arc::clone(&site));
        Box::new(move || {
            for turn in 0..ROUNDS {
                if forgets && turn.is_multiple_of(5) {
                    catalog.forget();
                }
                if catalog.index().is_none() {
                    let began = catalog.next_number();
                    let index = PluginIndex::new(vec![read_site(&catalog, &site, turn)]);
                    catalog.keep_all(began, Arc::new(index));
                }
            }
        })
    };
    let mut watchers = Vec::new();
    for _ in 0..2 {
        let (catalog, is_over) = (Arc::clone(&catalog), Arc::clone(&is_over));
        watchers.push(thread::spawn(move || {
            let mut highest = 0;
            while !is_over.load(Ordering::SeqCst) {
                if let Some(version) = tube_version(&catalog) {
                    assert!(version >= highest, "back from {highest} to {version}");
                    highest = version;
                }
            }
            highest
        }));
    }
    run_all(vec![
        refresher(0),
        refresher(1),
        refresher(2),
        rebuilder(true),
    ]);
    is_over.store(true, Ordering::SeqCst);
    for watcher in watchers {
        assert!(watcher.join().expect("the list never went back") > 0);
    }
}
