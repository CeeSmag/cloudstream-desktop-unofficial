//! Deterministic interleaving and concurrent stress race tests for [`ArtworkScope`].

use std::collections::HashMap;
use std::io::Cursor;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use crate::{
    ArtworkError, ArtworkFetcher, ArtworkLoader, ArtworkLoaderConfig, ArtworkRequest,
    ArtworkResult, ArtworkScope, ArtworkSize,
};

type FetchStep = (Option<Arc<FetchGate>>, Result<Vec<u8>, ArtworkError>);

fn solid_png(width: u32, height: u32) -> Vec<u8> {
    let image = image::RgbImage::from_pixel(width, height, image::Rgb([12, 34, 56]));
    let mut bytes = Vec::new();
    image
        .write_to(&mut Cursor::new(&mut bytes), image::ImageFormat::Png)
        .expect("encode png");
    bytes
}

fn tile_request(raw_url: &str) -> ArtworkRequest<'_> {
    ArtworkRequest {
        raw_url,
        size: ArtworkSize::Tile,
        headers: Vec::new(),
    }
}

/// Gate that blocks one worker call until released, notifying the test when entered.
struct FetchGate {
    entered: Mutex<bool>,
    entered_cv: Condvar,
    released: Mutex<bool>,
    released_cv: Condvar,
}

impl FetchGate {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            entered: Mutex::new(false),
            entered_cv: Condvar::new(),
            released: Mutex::new(false),
            released_cv: Condvar::new(),
        })
    }

    fn arrive_and_wait(&self) {
        *self.entered.lock().expect("entered") = true;
        self.entered_cv.notify_all();
        let mut released = self.released.lock().expect("released");
        while !*released {
            released = self.released_cv.wait(released).expect("wait");
        }
    }

    fn wait_entered(&self) {
        let mut entered = self.entered.lock().expect("entered");
        let deadline = Instant::now() + Duration::from_secs(2);
        while !*entered {
            let left = deadline.saturating_duration_since(Instant::now());
            assert!(!left.is_zero(), "worker never entered fetch gate");
            let (guard, _) = self.entered_cv.wait_timeout(entered, left).expect("wait");
            entered = guard;
        }
    }

    fn release(&self) {
        *self.released.lock().expect("released") = true;
        self.released_cv.notify_all();
    }
}

/// Scripted fetcher where each call can pause on an optional gate and return a custom result.
struct GatedFetcher {
    calls: Mutex<HashMap<String, usize>>,
    steps: Mutex<HashMap<String, Vec<FetchStep>>>,
}

impl GatedFetcher {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            calls: Mutex::new(HashMap::new()),
            steps: Mutex::new(HashMap::new()),
        })
    }

    fn script(
        &self,
        url: &str,
        gate: Option<Arc<FetchGate>>,
        result: Result<Vec<u8>, ArtworkError>,
    ) {
        self.steps
            .lock()
            .expect("steps")
            .entry(url.to_owned())
            .or_default()
            .push((gate, result));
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

impl ArtworkFetcher for GatedFetcher {
    fn fetch(&self, url: &str, _headers: &[(String, String)]) -> Result<Vec<u8>, ArtworkError> {
        *self
            .calls
            .lock()
            .expect("calls")
            .entry(url.to_owned())
            .or_default() += 1;
        let next = self
            .steps
            .lock()
            .expect("steps")
            .get_mut(url)
            .and_then(|list| (!list.is_empty()).then(|| list.remove(0)));
        if let Some((gate, result)) = next {
            if let Some(gate) = gate {
                gate.arrive_and_wait();
            }
            return result;
        }
        Ok(solid_png(4, 4))
    }
}

fn loader_with(fetcher: &Arc<GatedFetcher>, workers: usize) -> ArtworkLoader {
    ArtworkLoader::new(
        Arc::clone(fetcher) as Arc<dyn ArtworkFetcher>,
        ArtworkLoaderConfig {
            workers,
            memory_budget_bytes: 0,
            disk: None,
            ephemeral_disk: None,
        },
    )
}

fn send_answer(tx: &mpsc::Sender<ArtworkResult>) -> crate::ArtworkCallback {
    let tx = tx.clone();
    Box::new(move |result| tx.send(result).expect("send"))
}

fn recv_result(rx: &mpsc::Receiver<ArtworkResult>) -> ArtworkResult {
    rx.recv_timeout(Duration::from_secs(1)).expect("answer")
}

fn assert_cancelled(rx: &mpsc::Receiver<ArtworkResult>, count: usize) {
    for _ in 0..count {
        assert!(matches!(recv_result(rx), Err(ArtworkError::Cancelled)));
    }
}

fn flush_worker_with_sentinel(loader: &ArtworkLoader, url: &str) {
    let (tx, rx) = mpsc::channel();
    loader.request_without_memory_cache(tile_request(url), send_answer(&tx));
    assert!(recv_result(&rx).is_ok());
}

fn wait_until(limit: Duration, condition: impl Fn() -> bool) -> bool {
    let started = Instant::now();
    while started.elapsed() < limit {
        if condition() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    condition()
}

#[test]
fn cancel_scope_drops_queued_jobs_and_preserves_other_scopes() {
    let fetcher = GatedFetcher::new();
    let blocker_gate = FetchGate::new();
    let blocker_url = "https://img.test/blocker.png";
    fetcher.script(
        blocker_url,
        Some(Arc::clone(&blocker_gate)),
        Ok(solid_png(2, 2)),
    );
    let loader = loader_with(&fetcher, 1);
    let (scope_a, scope_b) = (loader.next_scope(), loader.next_scope());

    let (blocker_tx, blocker_rx) = mpsc::channel();
    loader.request_without_memory_cache(tile_request(blocker_url), send_answer(&blocker_tx));
    blocker_gate.wait_entered();

    let (a_tx, a_rx) = mpsc::channel();
    let (b_tx, b_rx) = mpsc::channel();
    for url in ["https://img.test/a1.png", "https://img.test/a2.png"] {
        loader.request_scoped_without_memory_cache(tile_request(url), scope_a, send_answer(&a_tx));
    }
    loader.request_scoped_without_memory_cache(
        tile_request("https://img.test/b1.png"),
        scope_b,
        send_answer(&b_tx),
    );

    assert_eq!(loader.cancel_scope(scope_a), 2);
    assert_cancelled(&a_rx, 2);

    blocker_gate.release();
    assert!(recv_result(&blocker_rx).is_ok());
    assert!(recv_result(&b_rx).is_ok());
    assert_eq!(fetcher.calls_for("https://img.test/a1.png"), 0);
    assert_eq!(fetcher.calls_for("https://img.test/a2.png"), 0);
    assert_eq!(fetcher.calls_for("https://img.test/b1.png"), 1);
    assert_eq!(loader.memory_used_bytes(), 0);
    assert_eq!(loader.pending_counts(), (0, 0));
}

#[test]
fn cancel_scope_during_in_flight_fetch_skips_decode_and_never_caches() {
    let fetcher = GatedFetcher::new();
    let gate = FetchGate::new();
    let url = "https://img.test/inflight.png";
    fetcher.script(url, Some(Arc::clone(&gate)), Ok(solid_png(16, 16)));
    let loader = loader_with(&fetcher, 1);
    let scope = loader.next_scope();

    let (tx, rx) = mpsc::channel();
    loader.request_scoped_without_memory_cache(tile_request(url), scope, send_answer(&tx));
    gate.wait_entered();

    assert_eq!(loader.cancel_scope(scope), 1);
    assert_cancelled(&rx, 1);

    gate.release();
    flush_worker_with_sentinel(&loader, "https://img.test/sentinel.png");

    assert_eq!(
        loader.decode_count(),
        1,
        "only the sentinel decoded; cancelled in-flight fetch skipped decode"
    );
    assert!(rx.try_recv().is_err(), "no duplicate delivery");
    assert_eq!(loader.memory_used_bytes(), 0);
    assert_eq!(loader.pending_counts(), (0, 0));
}

#[test]
fn cancel_scope_then_rerequest_same_url_delivers_only_new_job() {
    let fetcher = GatedFetcher::new();
    let (gate_old, gate_new) = (FetchGate::new(), FetchGate::new());
    let url = "https://img.test/shared-reopen.png";
    // Call #1 (cancelled old scope) fails with 500; call #2 (new scope) returns an 8x6 image.
    fetcher.script(
        url,
        Some(Arc::clone(&gate_old)),
        Err(ArtworkError::Status(500)),
    );
    fetcher.script(url, Some(Arc::clone(&gate_new)), Ok(solid_png(8, 6)));

    let loader = loader_with(&fetcher, 2);
    let (scope_old, scope_new) = (loader.next_scope(), loader.next_scope());

    let (old_tx, old_rx) = mpsc::channel();
    loader.request_scoped_without_memory_cache(tile_request(url), scope_old, send_answer(&old_tx));
    gate_old.wait_entered();
    assert_eq!(loader.cancel_scope(scope_old), 1);
    assert_cancelled(&old_rx, 1);

    let (new_tx, new_rx) = mpsc::channel();
    loader.request_scoped_without_memory_cache(tile_request(url), scope_new, send_answer(&new_tx));
    gate_new.wait_entered();

    gate_old.release();
    flush_worker_with_sentinel(&loader, "https://img.test/ping.png");
    assert!(
        new_rx.try_recv().is_err(),
        "stale cancelled job must never hijack or fail the newer scope's waiter"
    );

    gate_new.release();
    let artwork = recv_result(&new_rx).expect("new ok");
    assert_eq!((artwork.width, artwork.height), (8, 6));
    assert!(old_rx.try_recv().is_err(), "old scope never answered twice");
    assert_eq!(loader.pending_counts(), (0, 0));
}

#[test]
fn coalesced_shared_url_cancelling_one_scope_delivers_to_remaining_waiter() {
    let fetcher = GatedFetcher::new();
    let gate = FetchGate::new();
    let url = "https://img.test/coalesced.png";
    fetcher.script(url, Some(Arc::clone(&gate)), Ok(solid_png(6, 4)));

    let loader = loader_with(&fetcher, 1);
    let (scope_a, scope_b) = (loader.next_scope(), loader.next_scope());

    let (a_tx, a_rx) = mpsc::channel();
    let (b_tx, b_rx) = mpsc::channel();
    loader.request_scoped_without_memory_cache(tile_request(url), scope_a, send_answer(&a_tx));
    gate.wait_entered();
    loader.request_scoped_without_memory_cache(tile_request(url), scope_b, send_answer(&b_tx));

    assert_eq!(loader.cancel_scope(scope_a), 1);
    assert_cancelled(&a_rx, 1);

    gate.release();
    let artwork = recv_result(&b_rx).expect("b ok");
    assert_eq!((artwork.width, artwork.height), (6, 4));
    assert_eq!(fetcher.calls_for(url), 1);
    assert_eq!(loader.pending_counts(), (0, 0));
}

struct StressCounters {
    answered: AtomicUsize,
    duplicates: AtomicUsize,
}

impl StressCounters {
    fn callback(self: &Arc<Self>) -> crate::ArtworkCallback {
        let seen = Arc::new(AtomicUsize::new(0));
        let counters = Arc::clone(self);
        Box::new(move |_| {
            if seen.fetch_add(1, Ordering::SeqCst) > 0 {
                counters.duplicates.fetch_add(1, Ordering::SeqCst);
            }
            counters.answered.fetch_add(1, Ordering::SeqCst);
        })
    }
}

fn spawn_scoped_requester(
    loader: Arc<ArtworkLoader>,
    scopes: Arc<Vec<ArtworkScope>>,
    counters: Arc<StressCounters>,
    worker: usize,
) -> std::thread::JoinHandle<()> {
    std::thread::spawn(move || {
        for iter in 0..250 {
            let scope = scopes[(worker * 7 + iter) % scopes.len()];
            let url = format!("https://img.test/s-{}.png", iter % 32);
            loader.request_scoped_without_memory_cache(
                tile_request(&url),
                scope,
                counters.callback(),
            );
        }
    })
}

fn spawn_unscoped_requester(
    loader: Arc<ArtworkLoader>,
    counters: Arc<StressCounters>,
) -> std::thread::JoinHandle<()> {
    std::thread::spawn(move || {
        for iter in 0..200 {
            let url = format!("https://img.test/s-{}.png", iter % 16);
            loader.request_without_memory_cache(tile_request(&url), counters.callback());
        }
    })
}

fn spawn_scope_canceller(
    loader: Arc<ArtworkLoader>,
    scopes: Arc<Vec<ArtworkScope>>,
) -> std::thread::JoinHandle<()> {
    std::thread::spawn(move || {
        for round in 0..120 {
            let _ = loader.cancel_scope(scopes[round % scopes.len()]);
            std::thread::yield_now();
        }
    })
}

#[test]
fn stress_concurrent_scoped_requests_and_cancellations_answer_every_request_once() {
    let fetcher = GatedFetcher::new();
    let loader = Arc::new(loader_with(&fetcher, 4));
    let scopes: Arc<Vec<ArtworkScope>> = Arc::new((0..24).map(|_| loader.next_scope()).collect());
    let counters = Arc::new(StressCounters {
        answered: AtomicUsize::new(0),
        duplicates: AtomicUsize::new(0),
    });
    let mut handles: Vec<_> = (0..4)
        .map(|worker| {
            spawn_scoped_requester(
                Arc::clone(&loader),
                Arc::clone(&scopes),
                Arc::clone(&counters),
                worker,
            )
        })
        .collect();
    handles.push(spawn_unscoped_requester(
        Arc::clone(&loader),
        Arc::clone(&counters),
    ));
    handles.push(spawn_scope_canceller(
        Arc::clone(&loader),
        Arc::clone(&scopes),
    ));
    for handle in handles {
        handle.join().expect("thread finished without deadlock");
    }
    let total = 4 * 250 + 200;
    assert!(wait_until(Duration::from_secs(2), || {
        counters.answered.load(Ordering::SeqCst) == total
    }));
    assert_eq!(counters.duplicates.load(Ordering::SeqCst), 0);
    assert_eq!(loader.memory_used_bytes(), 0);
    assert!(wait_until(Duration::from_secs(1), || {
        loader.pending_counts() == (0, 0)
    }));
}
