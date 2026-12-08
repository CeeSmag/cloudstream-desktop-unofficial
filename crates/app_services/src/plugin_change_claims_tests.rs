use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc;

use super::*;

/// Longest a race test may take before it counts as a deadlock.
const JOIN_LIMIT: Duration = Duration::from_secs(20);

const QUICK: ClaimWaits = ClaimWaits {
    in_window: Duration::from_millis(200),
    other_window: Duration::from_millis(200),
    poll: Duration::from_millis(5),
};

struct Dir(PathBuf);

impl Dir {
    fn new(label: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("cs_claims_{label}_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        Self(dir)
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn a_claimed_plugin_waits_and_another_plugin_does_not() {
    let dir = Dir::new("in_window");
    let claims = Arc::new(ChangeClaims::default());
    let first = claims
        .claim(&dir.0, "ExamplePlugin.cs3", QUICK)
        .expect("claims");
    let other = claims.claim(&dir.0, "SampleLive.cs3", QUICK);
    assert!(other.is_ok(), "different plugins change in parallel");
    let started = Instant::now();
    let again = claims.claim(&dir.0, "ExamplePlugin.cs3", QUICK);
    assert!(
        matches!(again, Err(ServiceError::Busy(_))),
        "the wait is bounded"
    );
    assert!(started.elapsed() >= QUICK.in_window);
    drop(first);
    assert!(claims.claim(&dir.0, "ExamplePlugin.cs3", QUICK).is_ok());
}

#[test]
fn another_window_is_waited_for_and_then_refused() {
    let dir = Dir::new("other_window");
    let window_a = Arc::new(ChangeClaims::default());
    let window_b = Arc::new(ChangeClaims::default());
    let held = window_a
        .claim(&dir.0, "ExamplePlugin.cs3", QUICK)
        .expect("claims");
    let refused = window_b.claim(&dir.0, "ExamplePlugin.cs3", QUICK);
    let Err(ServiceError::Busy(message)) = refused else {
        panic!("another window must wait and give up: {refused:?}");
    };
    assert!(message.contains("another CloudStream window"), "{message}");
    assert!(
        window_b.claim(&dir.0, "SampleLive.cs3", QUICK).is_ok(),
        "another plugin is free in every window"
    );
    drop(held);
    assert!(window_b.claim(&dir.0, "ExamplePlugin.cs3", QUICK).is_ok());
}

#[test]
fn a_refused_window_lock_releases_the_in_window_claim() {
    let dir = Dir::new("release");
    let window_a = Arc::new(ChangeClaims::default());
    let window_b = Arc::new(ChangeClaims::default());
    let held = window_a
        .claim(&dir.0, "ExamplePlugin.cs3", QUICK)
        .expect("claims");
    assert!(window_b.claim(&dir.0, "ExamplePlugin.cs3", QUICK).is_err());
    drop(held);
    // Had the failed attempt kept its in-window claim, this would time out.
    assert!(window_b.claim(&dir.0, "ExamplePlugin.cs3", QUICK).is_ok());
}

/// Many threads in two "windows" claim two plugins over and over; at no moment do two holders
/// of one plugin overlap.
#[test]
fn stress_never_two_holders_of_one_plugin() {
    let dir = Dir::new("stress");
    let windows = [
        Arc::new(ChangeClaims::default()),
        Arc::new(ChangeClaims::default()),
    ];
    let inside: Arc<[AtomicUsize; 2]> = Arc::new([AtomicUsize::new(0), AtomicUsize::new(0)]);
    let overlaps = Arc::new(AtomicUsize::new(0));
    let patient = ClaimWaits {
        in_window: JOIN_LIMIT,
        other_window: JOIN_LIMIT,
        poll: Duration::from_millis(1),
    };
    let (done, finished) = mpsc::channel();
    for worker in 0..8_usize {
        let claims = Arc::clone(&windows[worker % 2]);
        let (dir, inside, overlaps, done) = (
            dir.0.clone(),
            Arc::clone(&inside),
            Arc::clone(&overlaps),
            done.clone(),
        );
        thread::spawn(move || {
            for round in 0..150_usize {
                let plugin = (worker + round) % 2;
                let name = ["ExamplePlugin.cs3", "SampleLive.cs3"][plugin];
                let claim = claims.claim(&dir, name, patient).expect("claims in time");
                if inside[plugin].fetch_add(1, Ordering::SeqCst) != 0 {
                    overlaps.fetch_add(1, Ordering::SeqCst);
                }
                thread::yield_now();
                inside[plugin].fetch_sub(1, Ordering::SeqCst);
                drop(claim);
            }
            let _ = done.send(());
        });
    }
    for _ in 0..8 {
        finished.recv_timeout(JOIN_LIMIT).expect("no deadlock");
    }
    assert_eq!(overlaps.load(Ordering::SeqCst), 0);
}
