use std::collections::HashSet;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Barrier, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use core_model::PlayableLink;
use extension_api::{VerifierJobId, VideoInterceptorId};

use super::*;

struct RecordingHooks {
    next: AtomicUsize,
    live_interceptors: Mutex<HashSet<String>>,
    live_verifiers: Mutex<HashSet<String>>,
    on_open_entered: Option<Arc<Barrier>>,
    on_open_release: Option<Arc<Barrier>>,
}

impl RecordingHooks {
    fn plain() -> Self {
        Self {
            next: AtomicUsize::new(1),
            live_interceptors: Mutex::new(HashSet::new()),
            live_verifiers: Mutex::new(HashSet::new()),
            on_open_entered: None,
            on_open_release: None,
        }
    }

    fn counts(&self) -> (usize, usize) {
        (
            self.live_interceptors.lock().expect("lock").len(),
            self.live_verifiers.lock().expect("lock").len(),
        )
    }
}

impl PlaybackLinkHooks for RecordingHooks {
    fn open_interceptor(&self, link: &PlayableLink) -> Option<VideoInterceptorId> {
        if let Some(entered) = &self.on_open_entered {
            entered.wait();
        }
        if let Some(release) = &self.on_open_release {
            release.wait();
        }
        let id = format!(
            "vi-{}-{}",
            link.name,
            self.next.fetch_add(1, Ordering::SeqCst)
        );
        self.live_interceptors
            .lock()
            .expect("lock")
            .insert(id.clone());
        Some(VideoInterceptorId(id))
    }

    fn close_interceptor(&self, id: &VideoInterceptorId) {
        self.live_interceptors
            .lock()
            .expect("lock")
            .remove(id.as_str());
    }

    fn start_verifier(&self, link: &PlayableLink) -> Option<VerifierJobId> {
        link.extractor_data.as_ref()?;
        let id = format!(
            "vj-{}-{}",
            link.name,
            self.next.fetch_add(1, Ordering::SeqCst)
        );
        self.live_verifiers.lock().expect("lock").insert(id.clone());
        Some(VerifierJobId(id))
    }

    fn cancel_verifier(&self, id: &VerifierJobId) {
        self.live_verifiers
            .lock()
            .expect("lock")
            .remove(id.as_str());
    }
}

fn link(name: &str) -> PlayableLink {
    PlayableLink {
        source: "SampleCine".to_owned(),
        name: name.to_owned(),
        url: format!("https://cdn.example/{name}.m3u8"),
        extractor_data: Some(format!("data-{name}")),
        ..PlayableLink::default()
    }
}

#[test]
fn deterministic_stop_during_open_video_interceptor_leaks_nothing() {
    let entered = Arc::new(Barrier::new(2));
    let release = Arc::new(Barrier::new(2));
    let hooks = Arc::new(RecordingHooks {
        next: AtomicUsize::new(1),
        live_interceptors: Mutex::new(HashSet::new()),
        live_verifiers: Mutex::new(HashSet::new()),
        on_open_entered: Some(Arc::clone(&entered)),
        on_open_release: Some(Arc::clone(&release)),
    });
    let state = Arc::new(ActiveHooksState::default());

    let state_bg = Arc::clone(&state);
    let hooks_bg = Arc::clone(&hooks);
    let handle = thread::spawn(move || state_bg.prepare(&*hooks_bg, &link("A")));

    entered.wait();
    state.release_all(&*hooks);
    release.wait();

    let prepared = handle.join().expect("thread");
    assert!(matches!(prepared, PreparedHooks::Superseded));
    assert_eq!(
        hooks.counts(),
        (0, 0),
        "late handles must be closed at once"
    );
}

#[test]
fn start_a_start_b_stop_leaves_one_live_then_zero_after_stop() {
    let hooks = RecordingHooks::plain();
    let state = ActiveHooksState::default();

    let PreparedHooks::Active { generation: g1, .. } = state.prepare(&hooks, &link("A")) else {
        panic!("expected A active");
    };
    assert_eq!(hooks.counts(), (1, 1));

    let PreparedHooks::Active { generation: g2, .. } = state.prepare(&hooks, &link("B")) else {
        panic!("expected B active");
    };
    assert_ne!(g1, g2);
    assert_eq!(hooks.counts(), (1, 1), "starting B must close A first");

    // Stale generation release from A must not drop B.
    state.release_if_generation(&hooks, g1);
    assert_eq!(hooks.counts(), (1, 1));

    state.release_all(&hooks);
    assert_eq!(hooks.counts(), (0, 0), "stop must leave zero live hooks");
}

#[test]
fn race_concurrent_start_a_start_b_and_stop_never_leaks_handles() {
    let hooks = Arc::new(RecordingHooks::plain());
    let state = Arc::new(ActiveHooksState::default());
    let barrier = Arc::new(Barrier::new(6));
    let mut threads = Vec::new();
    for worker in 0..6 {
        let hooks = Arc::clone(&hooks);
        let state = Arc::clone(&state);
        let barrier = Arc::clone(&barrier);
        threads.push(thread::spawn(move || {
            barrier.wait();
            let target = link(if worker % 2 == 0 { "A" } else { "B" });
            for round in 0..120 {
                if (worker + round) % 3 == 0 {
                    state.release_all(&*hooks);
                } else if let PreparedHooks::Active { generation, .. } =
                    state.prepare(&*hooks, &target)
                {
                    if round % 7 == 0 {
                        state.release_if_generation(&*hooks, generation);
                    }
                }
            }
        }));
    }
    let deadline = Instant::now() + Duration::from_secs(10);
    for handle in threads {
        while !handle.is_finished() && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(5));
        }
        assert!(handle.is_finished(), "race thread timed out");
        handle.join().expect("thread panicked");
    }
    let (vi_before_stop, vj_before_stop) = hooks.counts();
    assert!(vi_before_stop <= 1 && vj_before_stop <= 1);
    state.release_all(&*hooks);
    assert_eq!(hooks.counts(), (0, 0), "zero live handles after final stop");
}
