//! Loads posters on a few worker threads: one download per address however many tiles ask.
//!
//! The newest request is served first (the screen the viewer just opened), every request gets
//! exactly one answer (also when the loader stops), and an address loaded once is answered from
//! memory, then from disk, before the network.

use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};

use crate::artwork_load;
use crate::artwork_memory_cache::MemoryCache;
use crate::{
    poster_address_for, ArtworkError, ArtworkFetcher, ArtworkHeaders, ArtworkSize, DecodedArtwork,
    DiskCache,
};

/// What a request gets back.
pub type ArtworkResult = Result<Arc<DecodedArtwork>, ArtworkError>;
/// Called once with the outcome of a request, on a worker thread (or the caller's, when cached).
pub type ArtworkCallback = Box<dyn FnOnce(ArtworkResult) + Send>;

/// How many posters download at once by default: enough to fill a screen quickly, few enough
/// not to hammer one image host.
pub const DEFAULT_WORKERS: usize = 6;
/// Decoded posters kept in memory by default (about 190 tiles of 360x540).
pub const DEFAULT_MEMORY_BUDGET_BYTES: usize = 144 * 1024 * 1024;

/// What to load: an address, the size to decode it at and the headers to download it with.
pub struct ArtworkRequest<'a> {
    /// The poster's address as the provider gave it.
    pub raw_url: &'a str,
    /// How wide it is decoded.
    pub size: ArtworkSize,
    /// Headers sent if it has to be downloaded.
    pub headers: ArtworkHeaders,
}

/// How the loader is set up.
pub struct ArtworkLoaderConfig {
    /// Worker threads (at least one).
    pub workers: usize,
    /// Bytes of decoded posters kept in memory.
    pub memory_budget_bytes: usize,
    /// Folder for downloaded files, if any.
    pub disk: Option<DiskCache>,
}

impl Default for ArtworkLoaderConfig {
    fn default() -> Self {
        Self {
            workers: DEFAULT_WORKERS,
            memory_budget_bytes: DEFAULT_MEMORY_BUDGET_BYTES,
            disk: None,
        }
    }
}

pub(crate) struct Job {
    pub(crate) url: String,
    /// What the answer is filed under (the address, plus the size when it is a tile).
    pub(crate) key: String,
    pub(crate) size: ArtworkSize,
    pub(crate) headers: ArtworkHeaders,
    /// When false, skip disk load/save (details poster); memory cache still used.
    pub(crate) persist: bool,
}

struct JobSpec<'a> {
    raw_url: &'a str,
    size: ArtworkSize,
    headers: ArtworkHeaders,
    persist: bool,
    cache_in_memory: bool,
    on_done: ArtworkCallback,
}

struct WaitingEntry {
    callbacks: Vec<ArtworkCallback>,
    cache_in_memory: bool,
}

struct QueueState {
    /// Waiting downloads, newest last (served first).
    jobs: Vec<Job>,
    /// Everyone waiting for an address that is queued or loading.
    waiting: HashMap<String, WaitingEntry>,
    closed: bool,
}

pub(crate) struct Shared {
    state: Mutex<QueueState>,
    work_ready: Condvar,
    memory: Mutex<MemoryCache>,
    pub(crate) disk: Option<DiskCache>,
    pub(crate) fetcher: Arc<dyn ArtworkFetcher>,
    live_workers: AtomicUsize,
}

impl Shared {
    fn lock_state(&self) -> MutexGuard<'_, QueueState> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn lock_memory(&self) -> MutexGuard<'_, MemoryCache> {
        self.memory.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Downloads, shrinks and caches posters. Dropping it stops the workers.
pub struct ArtworkLoader {
    shared: Arc<Shared>,
}

impl ArtworkLoader {
    /// Starts the worker threads.
    pub fn new(fetcher: Arc<dyn ArtworkFetcher>, config: ArtworkLoaderConfig) -> Self {
        let shared = Arc::new(Shared {
            state: Mutex::new(QueueState {
                jobs: Vec::new(),
                waiting: HashMap::new(),
                closed: false,
            }),
            work_ready: Condvar::new(),
            memory: Mutex::new(MemoryCache::new(config.memory_budget_bytes)),
            disk: config.disk,
            fetcher,
            live_workers: AtomicUsize::new(0),
        });
        for index in 0..config.workers.max(1) {
            start_worker(&shared, index);
        }
        Self { shared }
    }

    /// The full-size poster for `raw_url` when it is already in memory.
    pub fn cached(&self, raw_url: &str) -> Option<Arc<DecodedArtwork>> {
        self.cached_sized(raw_url, ArtworkSize::Full)
    }

    /// The poster for `raw_url` at `size` when it is already in memory.
    pub fn cached_sized(&self, raw_url: &str, size: ArtworkSize) -> Option<Arc<DecodedArtwork>> {
        let url = poster_address_for(raw_url, size).ok()?;
        self.shared.lock_memory().get(&size.cache_key(&url))
    }

    /// Loads `raw_url` full size (sending `headers` if it has to be downloaded) and calls `on_done`
    /// once.
    pub fn request(&self, raw_url: &str, headers: ArtworkHeaders, on_done: ArtworkCallback) {
        let request = ArtworkRequest {
            raw_url,
            size: ArtworkSize::Full,
            headers,
        };
        self.request_sized(request, on_done);
    }

    /// Like [`Self::request`], at the request's size (tiles are decoded narrower and cost less
    /// memory; hero backdrops keep HD resolution).
    pub fn request_sized(&self, request: ArtworkRequest<'_>, on_done: ArtworkCallback) {
        self.enqueue(JobSpec {
            raw_url: request.raw_url,
            size: request.size,
            headers: request.headers,
            persist: true,
            cache_in_memory: true,
            on_done,
        });
    }

    /// Like [`Self::request_sized`], using the disk cache and in-flight deduplication without
    /// retaining a duplicate copy in the loader's memory cache (used when the UI owns the buffer).
    pub fn request_without_memory_cache(
        &self,
        request: ArtworkRequest<'_>,
        on_done: ArtworkCallback,
    ) {
        self.enqueue(JobSpec {
            raw_url: request.raw_url,
            size: request.size,
            headers: request.headers,
            persist: true,
            cache_in_memory: false,
            on_done,
        });
    }

    /// Like [`Self::request`], but never reads or writes the disk cache (details poster).
    pub fn request_ephemeral(
        &self,
        raw_url: &str,
        headers: ArtworkHeaders,
        on_done: ArtworkCallback,
    ) {
        self.request_ephemeral_sized(
            ArtworkRequest {
                raw_url,
                size: ArtworkSize::Full,
                headers,
            },
            on_done,
        );
    }

    /// Like [`Self::request_sized`], without touching the disk cache (hero backdrops and logos).
    pub fn request_ephemeral_sized(&self, request: ArtworkRequest<'_>, on_done: ArtworkCallback) {
        self.enqueue(JobSpec {
            raw_url: request.raw_url,
            size: request.size,
            headers: request.headers,
            persist: false,
            cache_in_memory: true,
            on_done,
        });
    }

    /// Drops every decoded size of `raw_url` from memory (details Back, Home refresh). Disk files
    /// are untouched.
    pub fn forget_memory(&self, raw_url: &str) {
        let mut memory = self.shared.lock_memory();
        for size in ArtworkSize::ALL {
            if let Ok(url) = poster_address_for(raw_url, size) {
                let _ = memory.forget(&size.cache_key(&url));
            }
        }
    }

    /// Drops every decoded image from the loader's in-memory cache; disk files stay untouched.
    pub fn clear_memory(&self) {
        self.shared.lock_memory().clear();
    }

    /// Cancels all queued requests that no worker has started yet, answering each cancelled caller
    /// with [`ArtworkError::Cancelled`]. In-flight requests still finish and answer their waiters.
    pub fn cancel_pending(&self) -> usize {
        let cancelled = {
            let mut state = self.shared.lock_state();
            let jobs = std::mem::take(&mut state.jobs);
            let mut callbacks = Vec::new();
            for job in jobs {
                if let Some(entry) = state.waiting.remove(&job.key) {
                    callbacks.extend(entry.callbacks);
                }
            }
            callbacks
        };
        let count = cancelled.len();
        for on_done in cancelled {
            on_done(Err(ArtworkError::Cancelled));
        }
        count
    }

    fn enqueue(&self, spec: JobSpec<'_>) {
        let url = match poster_address_for(spec.raw_url, spec.size) {
            Ok(url) => url,
            Err(error) => return (spec.on_done)(Err(error)),
        };
        let key = spec.size.cache_key(&url);
        let mut state = self.shared.lock_state();
        if state.closed {
            drop(state);
            return (spec.on_done)(Err(ArtworkError::ShutDown));
        }
        if let Some(artwork) = self.shared.lock_memory().get(&key) {
            drop(state);
            return (spec.on_done)(Ok(artwork));
        }
        if let Err(spec) = coalesce_waiter(&mut state, &key, spec) {
            queue_job(&mut state, url, key, spec);
            drop(state);
            self.shared.work_ready.notify_one();
        }
    }

    /// Stops the workers; every request still waiting is answered with [`ArtworkError::ShutDown`].
    pub fn shutdown(&self) {
        let waiting = {
            let mut state = self.shared.lock_state();
            state.closed = true;
            state.jobs.clear();
            std::mem::take(&mut state.waiting)
        };
        self.shared.work_ready.notify_all();
        for on_done in waiting.into_values().flat_map(|entry| entry.callbacks) {
            on_done(Err(ArtworkError::ShutDown));
        }
    }

    /// Worker threads still running (they end shortly after [`Self::shutdown`]).
    pub fn live_workers(&self) -> usize {
        self.shared.live_workers.load(Ordering::SeqCst)
    }
}

impl Drop for ArtworkLoader {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn start_worker(shared: &Arc<Shared>, index: usize) {
    let shared = Arc::clone(shared);
    shared.live_workers.fetch_add(1, Ordering::SeqCst);
    let started = std::thread::Builder::new()
        .name(format!("artwork-{index}"))
        .spawn({
            let shared = Arc::clone(&shared);
            move || {
                run_worker(&shared);
                shared.live_workers.fetch_sub(1, Ordering::SeqCst);
            }
        });
    if let Err(error) = started {
        shared.live_workers.fetch_sub(1, Ordering::SeqCst);
        tracing::error!(%error, "could not start a poster worker");
    }
}

fn coalesce_waiter<'a>(
    state: &mut QueueState,
    key: &str,
    spec: JobSpec<'a>,
) -> Result<(), JobSpec<'a>> {
    let Some(entry) = state.waiting.get_mut(key) else {
        return Err(spec);
    };
    entry.callbacks.push(spec.on_done);
    entry.cache_in_memory |= spec.cache_in_memory;
    if spec.persist {
        if let Some(job) = state.jobs.iter_mut().rev().find(|job| job.key == key) {
            job.persist = true;
        }
    }
    Ok(())
}

fn queue_job(state: &mut QueueState, url: String, key: String, spec: JobSpec<'_>) {
    state.waiting.insert(
        key.clone(),
        WaitingEntry {
            callbacks: vec![spec.on_done],
            cache_in_memory: spec.cache_in_memory,
        },
    );
    state.jobs.push(Job {
        url,
        key,
        size: spec.size,
        headers: spec.headers,
        persist: spec.persist,
    });
}

fn run_worker(shared: &Shared) {
    while let Some(job) = next_job(shared) {
        let result = artwork_load::load(shared, &job);
        let waiters = {
            let mut state = shared.lock_state();
            let entry = state.waiting.remove(&job.key);
            let should_cache = entry.as_ref().is_some_and(|e| e.cache_in_memory);
            if should_cache {
                if let Ok(artwork) = &result {
                    shared
                        .lock_memory()
                        .insert(job.key.clone(), Arc::clone(artwork));
                }
            }
            entry.map_or_else(Vec::new, |e| e.callbacks)
        };
        for on_done in waiters {
            on_done(result.clone());
        }
    }
}

fn next_job(shared: &Shared) -> Option<Job> {
    let mut state = shared.lock_state();
    loop {
        if state.closed {
            return None;
        }
        if let Some(job) = state.jobs.pop() {
            return Some(job);
        }
        state = shared
            .work_ready
            .wait(state)
            .unwrap_or_else(PoisonError::into_inner);
    }
}
