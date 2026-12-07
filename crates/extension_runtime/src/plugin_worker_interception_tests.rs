use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Barrier, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use core_model::{
    HomePage, LoadDetails, MainPageEntry, PlayableLink, PlayableLinks, ProviderInfo, SearchPage,
};
use extension_api::{
    GatewayError, InterceptedBodyChunk, InterceptedBodyId, InterceptedRequest,
    InterceptedResponseHead, ProviderGateway, VerifierJobId, VideoInterceptorId,
};

use crate::plugin_worker_pool::PluginWorkerPool;

static NEXT_HOOK_ID: AtomicUsize = AtomicUsize::new(1);

struct HookWorker {
    provider: String,
    shut_down: AtomicBool,
    open_interceptors: Mutex<Vec<String>>,
    open_verifiers: Mutex<Vec<String>>,
}

impl HookWorker {
    fn new(provider: &str) -> Self {
        Self {
            provider: provider.to_owned(),
            shut_down: AtomicBool::new(false),
            open_interceptors: Mutex::new(Vec::new()),
            open_verifiers: Mutex::new(Vec::new()),
        }
    }

    fn is_shut_down(&self) -> bool {
        self.shut_down.load(Ordering::SeqCst)
    }
}

impl ProviderGateway for HookWorker {
    fn load_extension(
        &self,
        _path: &Path,
        _trusted: bool,
    ) -> Result<Vec<ProviderInfo>, GatewayError> {
        Ok(vec![ProviderInfo {
            name: self.provider.clone(),
            ..ProviderInfo::default()
        }])
    }

    fn search(&self, _: &str, _: &str, _: u32) -> Result<SearchPage, GatewayError> {
        Ok(SearchPage::default())
    }

    fn main_page(
        &self,
        _: &str,
        _: u32,
        _: &MainPageEntry,
    ) -> Result<Option<HomePage>, GatewayError> {
        Ok(None)
    }

    fn load(&self, _: &str, _: &str) -> Result<Option<LoadDetails>, GatewayError> {
        Ok(None)
    }

    fn load_links(&self, _: &str, _: &str) -> Result<PlayableLinks, GatewayError> {
        Ok(PlayableLinks::default())
    }

    fn extract(&self, _: &str, _: Option<&str>) -> Result<PlayableLinks, GatewayError> {
        Ok(PlayableLinks::default())
    }

    fn shutdown(&self) {
        self.shut_down.store(true, Ordering::SeqCst);
    }

    fn open_video_interceptor(
        &self,
        _link: &PlayableLink,
    ) -> Result<Option<VideoInterceptorId>, GatewayError> {
        if self.is_shut_down() {
            return Err(GatewayError::Transport("worker shut down".to_owned()));
        }
        let id = format!(
            "vi-{}-{}",
            self.provider,
            NEXT_HOOK_ID.fetch_add(1, Ordering::SeqCst)
        );
        self.open_interceptors
            .lock()
            .expect("lock")
            .push(id.clone());
        Ok(Some(VideoInterceptorId(id)))
    }

    fn open_direct_tls_client(&self) -> Result<Option<VideoInterceptorId>, GatewayError> {
        if self.is_shut_down() {
            return Err(GatewayError::Transport("worker shut down".to_owned()));
        }
        let id = format!(
            "tls-{}-{}",
            self.provider,
            NEXT_HOOK_ID.fetch_add(1, Ordering::SeqCst)
        );
        self.open_interceptors
            .lock()
            .expect("lock")
            .push(id.clone());
        Ok(Some(VideoInterceptorId(id)))
    }

    fn intercepted_fetch(
        &self,
        id: &VideoInterceptorId,
        _request: &InterceptedRequest,
    ) -> Result<InterceptedResponseHead, GatewayError> {
        if self.is_shut_down() {
            return Err(GatewayError::Transport("worker shut down".to_owned()));
        }
        let body = format!(
            "vb-{}-{}",
            id.as_str(),
            NEXT_HOOK_ID.fetch_add(1, Ordering::SeqCst)
        );
        Ok(InterceptedResponseHead {
            status: 200,
            headers: vec![(
                "Content-Type".to_owned(),
                "application/octet-stream".to_owned(),
            )],
            body_id: InterceptedBodyId(body),
        })
    }

    fn read_intercepted_body(
        &self,
        _body_id: &InterceptedBodyId,
        _max_bytes: usize,
    ) -> Result<InterceptedBodyChunk, GatewayError> {
        if self.is_shut_down() {
            return Err(GatewayError::Transport("worker shut down".to_owned()));
        }
        Ok(InterceptedBodyChunk {
            bytes: Vec::new(),
            eof: true,
        })
    }

    fn close_video_interceptor(&self, id: &VideoInterceptorId) -> Result<(), GatewayError> {
        self.open_interceptors
            .lock()
            .expect("lock")
            .retain(|entry| entry != id.as_str());
        Ok(())
    }

    fn start_verifier_job(
        &self,
        link: &PlayableLink,
    ) -> Result<Option<VerifierJobId>, GatewayError> {
        if self.is_shut_down() {
            return Err(GatewayError::Transport("worker shut down".to_owned()));
        }
        if link.extractor_data.is_none() {
            return Ok(None);
        }
        let id = format!(
            "vj-{}-{}",
            self.provider,
            NEXT_HOOK_ID.fetch_add(1, Ordering::SeqCst)
        );
        self.open_verifiers.lock().expect("lock").push(id.clone());
        Ok(Some(VerifierJobId(id)))
    }

    fn cancel_verifier_job(&self, id: &VerifierJobId) -> Result<(), GatewayError> {
        self.open_verifiers
            .lock()
            .expect("lock")
            .retain(|entry| entry != id.as_str());
        Ok(())
    }
}

type SpawnedWorkers = Arc<Mutex<Vec<Arc<HookWorker>>>>;

fn two_plugin_pool() -> (Arc<PluginWorkerPool>, SpawnedWorkers) {
    let spawned = Arc::new(Mutex::new(Vec::<Arc<HookWorker>>::new()));
    let names = Arc::new(Mutex::new(
        vec!["Alpha", "Beta", "Alpha", "Beta", "Alpha", "Beta"].into_iter(),
    ));
    let spawned_clone = Arc::clone(&spawned);
    let pool = Arc::new(PluginWorkerPool::with_spawn(Arc::new(move |_| {
        let name = names.lock().expect("lock").next().unwrap_or("Extra");
        let worker = Arc::new(HookWorker::new(name));
        spawned_clone
            .lock()
            .expect("lock")
            .push(Arc::clone(&worker));
        worker
    })));
    pool.load_extension(Path::new("/ext/Alpha.cs3"), false)
        .expect("load Alpha");
    pool.load_extension(Path::new("/ext/Beta.cs3"), false)
        .expect("load Beta");
    (pool, spawned)
}

fn sample_link(source: &str, extractor_data: Option<&str>) -> PlayableLink {
    PlayableLink {
        source: source.to_owned(),
        url: "https://cdn.example/video.m3u8".to_owned(),
        extractor_data: extractor_data.map(str::to_owned),
        ..PlayableLink::default()
    }
}

#[test]
fn unknown_source_returns_none_without_waking_any_worker() {
    let (pool, spawned) = two_plugin_pool();
    pool.set_resident_worker_limit(Some(1));
    let count_before = spawned.lock().expect("lock").len();

    assert_eq!(
        pool.open_video_interceptor(&sample_link("ExternalHoster", None))
            .expect("ok"),
        None
    );
    assert_eq!(
        pool.start_verifier_job(&sample_link("ExternalHoster", Some("tok")))
            .expect("ok"),
        None
    );
    assert_eq!(spawned.lock().expect("lock").len(), count_before);
}

#[test]
fn active_interceptor_and_verifier_prevent_parking_until_closed() {
    let (pool, spawned) = two_plugin_pool();
    pool.set_resident_worker_limit(Some(1));
    // Resident cap 1 parked Alpha (oldest) and kept Beta live.
    let alpha_link = sample_link("Alpha", Some("keep-alive"));
    let vi = pool
        .open_video_interceptor(&alpha_link)
        .expect("open")
        .expect("id");
    let vj = pool
        .start_verifier_job(&alpha_link)
        .expect("start")
        .expect("id");
    // Open a body too, to ensure closing the interceptor clears owned bodies as well.
    let _head = pool
        .intercepted_fetch(
            &vi,
            &InterceptedRequest {
                url: "https://cdn.example/master.m3u8".to_owned(),
                headers: Vec::new(),
                range: None,
            },
        )
        .expect("fetch");

    let alpha_worker = Arc::clone(spawned.lock().expect("lock").last().expect("alpha revived"));
    assert!(!alpha_worker.is_shut_down());

    // Calling Beta revives Beta, which would normally park Alpha under resident_limit = 1.
    pool.search("Beta", "q", 1).expect("search Beta");
    assert!(
        !alpha_worker.is_shut_down(),
        "Alpha must not be parked while its interceptor and verifier job are open"
    );

    // Closing only the interceptor still leaves the verifier job pinning Alpha.
    pool.close_video_interceptor(&vi).expect("close vi");
    assert!(
        !alpha_worker.is_shut_down(),
        "Alpha stays pinned by the active verifier job"
    );

    // Cancelling the verifier job drops the last pin; the next Beta call now parks Alpha.
    pool.cancel_verifier_job(&vj).expect("cancel vj");
    pool.search("Beta", "q2", 1).expect("search Beta again");
    assert!(
        alpha_worker.is_shut_down(),
        "Alpha should be parked once its interceptor and verifier job both end"
    );
}

#[test]
fn race_hook_pinning_never_parks_live_interceptor_under_cap_one() {
    let pool = capped_two_provider_pool();
    let barrier = Arc::new(Barrier::new(5));
    let mut handles: Vec<_> = (0..4)
        .map(|idx| {
            let provider = if idx % 2 == 0 { "Alpha" } else { "Beta" };
            spawn_hook_hammer(Arc::clone(&pool), Arc::clone(&barrier), provider)
        })
        .collect();
    handles.push(spawn_search_hammer(Arc::clone(&pool), barrier));
    join_all_within(handles, Duration::from_secs(10));
    assert!(
        pool.lock_maps().live_count() <= 1,
        "after all hooks close, resident limit 1 holds again (live={})",
        pool.lock_maps().live_count()
    );
    let _ = PathBuf::from("/ext/Alpha.cs3");
}

fn capped_two_provider_pool() -> Arc<PluginWorkerPool> {
    let counter = Arc::new(AtomicUsize::new(0));
    let pool = Arc::new(PluginWorkerPool::with_spawn(Arc::new(move |_| {
        let idx = counter.fetch_add(1, Ordering::SeqCst);
        let name = if idx.is_multiple_of(2) {
            "Alpha"
        } else {
            "Beta"
        };
        Arc::new(HookWorker::new(name))
    })));
    pool.load_extension(Path::new("/ext/Alpha.cs3"), false)
        .expect("load Alpha");
    pool.load_extension(Path::new("/ext/Beta.cs3"), false)
        .expect("load Beta");
    pool.set_resident_worker_limit(Some(1));
    pool
}

fn spawn_hook_hammer(
    pool: Arc<PluginWorkerPool>,
    barrier: Arc<Barrier>,
    provider: &'static str,
) -> thread::JoinHandle<()> {
    thread::spawn(move || {
        barrier.wait();
        let link = sample_link(provider, Some("tok"));
        let req = InterceptedRequest {
            url: "https://cdn.example/seg.ts".to_owned(),
            headers: Vec::new(),
            range: None,
        };
        for _ in 0..80 {
            let vi = pool
                .open_video_interceptor(&link)
                .expect("open")
                .expect("id");
            let head = pool
                .intercepted_fetch(&vi, &req)
                .expect("worker stays pinned");
            let chunk = pool
                .read_intercepted_body(&head.body_id, 4096)
                .expect("body pinned");
            assert!(chunk.eof);
            pool.close_video_interceptor(&vi).expect("close");
        }
    })
}

fn spawn_search_hammer(
    pool: Arc<PluginWorkerPool>,
    barrier: Arc<Barrier>,
) -> thread::JoinHandle<()> {
    thread::spawn(move || {
        barrier.wait();
        for round in 0..160usize {
            let provider = if round.is_multiple_of(2) {
                "Alpha"
            } else {
                "Beta"
            };
            let _ = pool.search(provider, "test", 1);
        }
    })
}

#[test]
fn direct_tls_client_returns_none_when_no_worker_is_live_and_pins_when_live() {
    let empty_pool = PluginWorkerPool::with_spawn(Arc::new(|_| Arc::new(HookWorker::new("Idle"))));
    assert_eq!(
        empty_pool.open_direct_tls_client().expect("empty pool"),
        None,
        "must not spawn a worker when none is live"
    );

    let pool = capped_two_provider_pool();
    let tls_id = pool
        .open_direct_tls_client()
        .expect("open tls")
        .expect("handle");
    assert!(tls_id.as_str().starts_with("tls-"));
    let req = InterceptedRequest {
        url: "https://cdn.example/master.m3u8".to_owned(),
        headers: Vec::new(),
        range: None,
    };
    let head = pool.intercepted_fetch(&tls_id, &req).expect("fetch");
    let chunk = pool
        .read_intercepted_body(&head.body_id, 4096)
        .expect("read");
    assert!(chunk.eof);

    // Worker stays pinned while direct TLS handle is open even when another provider runs.
    assert_eq!(pool.park_idle_workers(), 0);
    pool.close_video_interceptor(&tls_id).expect("close");
    assert_eq!(pool.park_idle_workers(), 1);
}

#[test]
fn race_direct_tls_client_never_parks_live_handle_under_cap_one() {
    let pool = capped_two_provider_pool();
    let barrier = Arc::new(Barrier::new(4));
    let mut handles: Vec<_> = (0..3)
        .map(|_| {
            let pool = Arc::clone(&pool);
            let barrier = Arc::clone(&barrier);
            thread::spawn(move || {
                barrier.wait();
                let req = InterceptedRequest {
                    url: "https://cdn.example/playlist.m3u8".to_owned(),
                    headers: Vec::new(),
                    range: None,
                };
                for _ in 0..80 {
                    if let Some(id) = pool.open_direct_tls_client().expect("open") {
                        let head = pool.intercepted_fetch(&id, &req).expect("pinned fetch");
                        let chunk = pool
                            .read_intercepted_body(&head.body_id, 4096)
                            .expect("pinned read");
                        assert!(chunk.eof);
                        pool.close_video_interceptor(&id).expect("close");
                    }
                }
            })
        })
        .collect();
    handles.push(spawn_search_hammer(Arc::clone(&pool), barrier));
    join_all_within(handles, Duration::from_secs(10));
    assert!(pool.lock_maps().live_count() <= 1);
}

fn join_all_within(handles: Vec<thread::JoinHandle<()>>, limit: Duration) {
    let deadline = Instant::now() + limit;
    for handle in handles {
        while !handle.is_finished() && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(5));
        }
        assert!(handle.is_finished(), "race thread timed out / deadlocked");
        handle.join().expect("thread panicked");
    }
}
