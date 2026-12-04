use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{mpsc, Arc, Barrier, Mutex};
use std::thread;
use std::time::Duration;

use crate::worker::AwakeBackend;
use crate::DisplayAwake;

#[derive(Default)]
struct Recorder {
    events: Mutex<Vec<&'static str>>,
    active: AtomicUsize,
    max_active: AtomicUsize,
    double_acquire: AtomicBool,
    double_release: AtomicBool,
    fail_acquire: AtomicBool,
}

impl Recorder {
    fn events(&self) -> Vec<&'static str> {
        self.events.lock().unwrap().clone()
    }
}

struct FakeBackend {
    recorder: Arc<Recorder>,
}

impl AwakeBackend for FakeBackend {
    type Guard = ();

    fn acquire(&mut self) -> Option<Self::Guard> {
        if self.recorder.fail_acquire.load(Ordering::SeqCst) {
            self.recorder.events.lock().unwrap().push("acquire_failed");
            return None;
        }
        let prev = self.recorder.active.fetch_add(1, Ordering::SeqCst);
        if prev != 0 {
            self.recorder.double_acquire.store(true, Ordering::SeqCst);
        }
        self.recorder
            .max_active
            .fetch_max(prev + 1, Ordering::SeqCst);
        self.recorder.events.lock().unwrap().push("acquire");
        Some(())
    }

    fn release(&mut self, _guard: Self::Guard) {
        let prev = self.recorder.active.fetch_sub(1, Ordering::SeqCst);
        if prev != 1 {
            self.recorder.double_release.store(true, Ordering::SeqCst);
        }
        self.recorder.events.lock().unwrap().push("release");
    }
}

#[test]
fn set_active_acquires_and_releases_once_per_transition() {
    let recorder = Arc::new(Recorder::default());
    let awake = DisplayAwake::with_backend(FakeBackend {
        recorder: Arc::clone(&recorder),
    });

    awake.set_active(false);
    awake.set_active(true);
    awake.worker.wait_until_settled(true);
    awake.set_active(true);
    awake.set_active(false);
    awake.worker.wait_until_settled(false);
    awake.set_active(false);
    drop(awake);

    assert_eq!(recorder.events(), vec!["acquire", "release"]);
    assert_eq!(recorder.active.load(Ordering::SeqCst), 0);
}

#[test]
fn drop_while_active_always_releases_held_guard() {
    let recorder = Arc::new(Recorder::default());
    let awake = DisplayAwake::with_backend(FakeBackend {
        recorder: Arc::clone(&recorder),
    });

    awake.set_active(true);
    awake.worker.wait_until_settled(true);
    drop(awake);

    assert_eq!(recorder.events(), vec!["acquire", "release"]);
    assert_eq!(recorder.active.load(Ordering::SeqCst), 0);
}

#[test]
fn failed_acquire_does_not_busy_loop_and_retries_only_after_reset() {
    let recorder = Arc::new(Recorder::default());
    recorder.fail_acquire.store(true, Ordering::SeqCst);
    let awake = DisplayAwake::with_backend(FakeBackend {
        recorder: Arc::clone(&recorder),
    });

    awake.set_active(true);
    awake.worker.wait_until_settled(true);
    assert_eq!(recorder.events(), vec!["acquire_failed"]);

    recorder.fail_acquire.store(false, Ordering::SeqCst);
    awake.set_active(false);
    awake.worker.wait_until_settled(false);
    awake.set_active(true);
    awake.worker.wait_until_settled(true);
    drop(awake);

    assert_eq!(
        recorder.events(),
        vec!["acquire_failed", "acquire", "release"]
    );
}

#[test]
fn stress_concurrent_toggles_never_double_acquire_or_leak() {
    let recorder = Arc::new(Recorder::default());
    let awake = Arc::new(DisplayAwake::with_backend(FakeBackend {
        recorder: Arc::clone(&recorder),
    }));

    let mut threads = Vec::new();
    for worker_idx in 0..4usize {
        let awake = Arc::clone(&awake);
        threads.push(thread::spawn(move || {
            for iter in 0..2_000usize {
                awake.set_active((iter + worker_idx) % 2 == 0);
            }
        }));
    }

    let (done_tx, done_rx) = mpsc::channel();
    thread::spawn(move || {
        for handle in threads {
            handle.join().unwrap();
        }
        let _ = done_tx.send(());
    });
    done_rx
        .recv_timeout(Duration::from_secs(5))
        .expect("stress threads must finish without deadlock");

    let awake = Arc::try_unwrap(awake).ok().expect("unique handle left");
    drop(awake);

    assert!(!recorder.double_acquire.load(Ordering::SeqCst));
    assert!(!recorder.double_release.load(Ordering::SeqCst));
    assert!(recorder.max_active.load(Ordering::SeqCst) <= 1);
    assert_eq!(recorder.active.load(Ordering::SeqCst), 0);
}

struct BlockingAcquireBackend {
    entered_acquire: mpsc::Sender<()>,
    unblock_acquire: Arc<Barrier>,
    released_tx: mpsc::Sender<()>,
    active: Arc<AtomicUsize>,
}

impl AwakeBackend for BlockingAcquireBackend {
    type Guard = ();

    fn acquire(&mut self) -> Option<Self::Guard> {
        let _ = self.entered_acquire.send(());
        self.unblock_acquire.wait();
        self.active.fetch_add(1, Ordering::SeqCst);
        Some(())
    }

    fn release(&mut self, _guard: Self::Guard) {
        self.active.fetch_sub(1, Ordering::SeqCst);
        let _ = self.released_tx.send(());
    }
}

#[test]
fn deterministic_interleaving_deactivating_during_in_flight_acquire_releases_immediately() {
    let (entered_tx, entered_rx) = mpsc::channel();
    let (released_tx, released_rx) = mpsc::channel();
    let unblock = Arc::new(Barrier::new(2));
    let active = Arc::new(AtomicUsize::new(0));
    let awake = DisplayAwake::with_backend(BlockingAcquireBackend {
        entered_acquire: entered_tx,
        unblock_acquire: Arc::clone(&unblock),
        released_tx,
        active: Arc::clone(&active),
    });

    awake.set_active(true);
    entered_rx
        .recv_timeout(Duration::from_secs(2))
        .expect("worker entered acquire");

    awake.set_active(false);
    unblock.wait();

    released_rx
        .recv_timeout(Duration::from_secs(2))
        .expect("worker must immediately release the newly acquired guard");
    assert_eq!(active.load(Ordering::SeqCst), 0);
    drop(awake);
}

#[test]
fn deterministic_interleaving_drop_during_in_flight_acquire_releases_before_returning() {
    let (entered_tx, entered_rx) = mpsc::channel();
    let (released_tx, released_rx) = mpsc::channel();
    let unblock = Arc::new(Barrier::new(2));
    let active = Arc::new(AtomicUsize::new(0));
    let awake = DisplayAwake::with_backend(BlockingAcquireBackend {
        entered_acquire: entered_tx,
        unblock_acquire: Arc::clone(&unblock),
        released_tx,
        active: Arc::clone(&active),
    });

    awake.set_active(true);
    entered_rx
        .recv_timeout(Duration::from_secs(2))
        .expect("worker entered acquire");

    let dropper = thread::spawn(move || drop(awake));
    unblock.wait();

    released_rx
        .recv_timeout(Duration::from_secs(2))
        .expect("shutdown must release the in-flight guard");
    dropper.join().unwrap();
    assert_eq!(active.load(Ordering::SeqCst), 0);
}

#[test]
fn platform_backend_toggles_and_drops_without_panicking() {
    let awake = DisplayAwake::start("CloudStream", "Automated wake-lock test");
    awake.set_active(true);
    awake.worker.wait_until_settled(true);
    awake.set_active(false);
    awake.worker.wait_until_settled(false);
    drop(awake);
}
