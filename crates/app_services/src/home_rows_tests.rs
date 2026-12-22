//! Home rows: at most four at once, one at a time where the provider asks, none after a stop.

use std::path::Path;
use std::sync::{Arc, Condvar, Mutex};
use std::time::Instant;

use core_model::{LoadDetails, MainPageEntry, PlayableLinks, SearchPage};
use extension_api::{GatewayError, ProviderGateway};

use super::*;

/// Answers each row after `delay`, counting how many are asked for together.
#[derive(Default)]
struct RowGateway {
    delay: Duration,
    /// Whether a row waits until [`ROW_WORKERS`] rows were under way together (two seconds at
    /// most, so asking for fewer fails instead of hanging).
    meets: bool,
    met: Condvar,
    now: AtomicUsize,
    most: AtomicUsize,
    asked: Mutex<Vec<String>>,
}

fn refused<T>() -> Result<T, GatewayError> {
    Err(GatewayError::Unavailable("not in this test".to_owned()))
}

impl ProviderGateway for RowGateway {
    fn main_page(
        &self,
        _: &str,
        _: u32,
        entry: &MainPageEntry,
    ) -> Result<Option<HomePage>, GatewayError> {
        let now = self.now.fetch_add(1, Ordering::SeqCst) + 1;
        self.most.fetch_max(now, Ordering::SeqCst);
        let mut asked = self.asked.lock().expect("lock");
        asked.push(entry.name.clone());
        self.met.notify_all();
        if self.meets {
            let is_alone = |_: &mut Vec<String>| self.most.load(Ordering::SeqCst) < ROW_WORKERS;
            let limit = Duration::from_secs(2);
            let waited = self.met.wait_timeout_while(asked, limit, is_alone);
            drop(waited.expect("lock"));
        } else {
            drop(asked);
        }
        std::thread::sleep(self.delay);
        self.now.fetch_sub(1, Ordering::SeqCst);
        if entry.name == "broken" {
            return refused();
        }
        Ok(Some(HomePage::default()))
    }

    fn load_extension(&self, _: &Path, _: bool) -> Result<Vec<ProviderInfo>, GatewayError> {
        refused()
    }
    fn search(&self, _: &str, _: &str, _: u32) -> Result<SearchPage, GatewayError> {
        refused()
    }
    fn load(&self, _: &str, _: &str) -> Result<Option<LoadDetails>, GatewayError> {
        refused()
    }
    fn load_links(&self, _: &str, _: &str) -> Result<PlayableLinks, GatewayError> {
        refused()
    }
    fn extract(&self, _: &str, _: Option<&str>) -> Result<PlayableLinks, GatewayError> {
        refused()
    }
}

fn provider(rows: &[&str]) -> ProviderInfo {
    let entries = rows.iter().map(|name| MainPageEntry {
        name: (*name).to_owned(),
        ..MainPageEntry::default()
    });
    ProviderInfo {
        name: "SampleCine".to_owned(),
        has_main_page: true,
        main_page: entries.collect(),
        ..ProviderInfo::default()
    }
}

fn answers(gateway: &Arc<RowGateway>, provider: &ProviderInfo) -> Vec<(usize, bool)> {
    let service = CatalogService::new(gateway.clone());
    let answers = Mutex::new(Vec::new());
    service.home_rows(provider, &AtomicBool::new(false), &|index, answer| {
        answers.lock().expect("lock").push((index, answer.is_ok()));
    });
    let mut answers = answers.into_inner().expect("lock");
    answers.sort_unstable();
    answers
}

#[test]
fn home_rows_asks_four_at_once_and_answers_every_row_once() {
    let gateway = Arc::new(RowGateway {
        meets: true,
        ..RowGateway::default()
    });
    let rows = ["a", "b", "broken", "d", "e", "f", "g", "h"];
    let expected: Vec<(usize, bool)> = (0..8).map(|index| (index, index != 2)).collect();
    assert_eq!(answers(&gateway, &provider(&rows)), expected);
    assert_eq!(gateway.most.load(Ordering::SeqCst), ROW_WORKERS);
}

#[test]
fn home_rows_race_answers_each_row_exactly_once() {
    let names: Vec<String> = (0..23).map(|row| row.to_string()).collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let provider = provider(&names);
    for _ in 0..200 {
        let gateway = Arc::new(RowGateway::default());
        let expected: Vec<(usize, bool)> = (0..23).map(|index| (index, true)).collect();
        assert_eq!(answers(&gateway, &provider), expected);
        assert!(gateway.most.load(Ordering::SeqCst) <= ROW_WORKERS);
    }
}

#[test]
fn home_rows_of_a_sequential_provider_come_one_by_one_with_its_pause() {
    let gateway = Arc::new(RowGateway {
        delay: Duration::from_millis(5),
        ..RowGateway::default()
    });
    let provider = ProviderInfo {
        sequential_main_page: true,
        sequential_main_page_delay: 40,
        ..provider(&["a", "b", "c"])
    };
    let started = Instant::now();
    assert_eq!(answers(&gateway, &provider).len(), 3);
    assert!(
        started.elapsed() >= Duration::from_millis(80),
        "two pauses of 40 ms"
    );
    assert_eq!(gateway.most.load(Ordering::SeqCst), 1);
    assert_eq!(*gateway.asked.lock().expect("lock"), ["a", "b", "c"]);
}

#[test]
fn row_delay_ignores_a_negative_value_and_caps_a_huge_one() {
    let with_delay = |millis| ProviderInfo {
        sequential_main_page_delay: millis,
        ..ProviderInfo::default()
    };
    assert_eq!(row_delay(&with_delay(-5)), Duration::ZERO);
    assert_eq!(row_delay(&with_delay(250)), Duration::from_millis(250));
    assert_eq!(row_delay(&with_delay(i64::MAX)), MAX_ROW_DELAY);
}

#[test]
fn home_rows_asks_for_nothing_more_after_a_stop() {
    let gateway = Arc::new(RowGateway::default());
    let service = CatalogService::new(gateway.clone());
    let provider = ProviderInfo {
        sequential_main_page: true,
        ..provider(&["a", "b", "c"])
    };
    let stop = AtomicBool::new(false);
    service.home_rows(&provider, &stop, &|index, _| {
        if index == 1 {
            stop.store(true, Ordering::SeqCst);
        }
    });
    assert_eq!(*gateway.asked.lock().expect("lock"), ["a", "b"]);
}
