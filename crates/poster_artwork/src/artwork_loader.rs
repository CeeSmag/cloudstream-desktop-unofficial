//! Loads posters on a few worker threads: one download per address however many tiles ask.
//!
//! The newest request is served first (the screen the viewer just opened), every request gets
//! exactly one answer (also when cancelled or stopped), and an address loaded once is answered
//! from memory, then from disk, before the network.

use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};

use crate::artwork_ephemeral_cache::{DiskCacheTier, EphemeralDiskStore};
use crate::artwork_failures::FailedAddresses;
use crate::artwork_load;
use crate::artwork_memory_cache::MemoryCache;
use crate::artwork_queue::{ArtworkScope, Job, QueueState, Waiter};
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
    /// Folder for persistent Layer 2 Main-page poster files, if any.
    pub disk: Option<DiskCache>,
    /// Folder for ephemeral Layer 3 Details artwork files, wiped on Details exit.
    pub ephemeral_disk: Option<DiskCache>,
}

impl Default for ArtworkLoaderConfig {
    fn default() -> Self {
        Self {
            workers: DEFAULT_WORKERS,
            memory_budget_bytes: DEFAULT_MEMORY_BUDGET_BYTES,
            disk: None,
            ephemeral_disk: None,
        }
    }
}

struct JobSpec<'a> {
    raw_url: &'a str,
    size: ArtworkSize,
    headers: ArtworkHeaders,
    disk_tier: DiskCacheTier,
    cache_in_memory: bool,
    scope: Option<ArtworkScope>,
    on_done: ArtworkCallback,
}

pub(crate) struct Shared {
    state: Mutex<QueueState>,
    work_ready: Condvar,
    memory: Mutex<MemoryCache>,
    pub(crate) disk: Option<DiskCache>,
    pub(crate) ephemeral: EphemeralDiskStore,
    pub(crate) fetcher: Arc<dyn ArtworkFetcher>,
    /// Requests that failed in a way another try will not fix (`artwork_failures.rs`).
    pub(crate) failures: FailedAddresses,
    live_workers: AtomicUsize,
    next_scope_id: AtomicU64,
    decode_count: AtomicUsize,
}

impl Shared {
    fn lock_state(&self) -> MutexGuard<'_, QueueState> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn lock_memory(&self) -> MutexGuard<'_, MemoryCache> {
        self.memory.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn is_job_live(&self, key: &str, job_id: u64) -> bool {
        self.lock_state().is_job_live(key, job_id)
    }

    pub(crate) fn record_decode(&self) {
        self.decode_count.fetch_add(1, Ordering::Relaxed);
    }
}

/// Downloads, shrinks and caches posters. Dropping it stops the workers.
pub struct ArtworkLoader {
    shared: Arc<Shared>,
}

impl ArtworkLoader {
    /// Starts the worker threads.
    pub fn new(fetcher: Arc<dyn ArtworkFetcher>, config: ArtworkLoaderConfig) -> Self {
        let ephemeral_dir = config
            .ephemeral_disk
            .as_ref()
            .map(|cache| cache.dir().to_path_buf());
        let shared = Arc::new(Shared {
            state: Mutex::new(QueueState::new()),
            work_ready: Condvar::new(),
            memory: Mutex::new(MemoryCache::new(config.memory_budget_bytes)),
            disk: config.disk,
            ephemeral: EphemeralDiskStore::new(ephemeral_dir),
            fetcher,
            failures: FailedAddresses::default(),
            live_workers: AtomicUsize::new(0),
            next_scope_id: AtomicU64::new(1),
            decode_count: AtomicUsize::new(0),
        });
        for index in 0..config.workers.max(1) {
            start_worker(&shared, index);
        }
        Self { shared }
    }

    /// Allocates a fresh opaque [`ArtworkScope`] for cancelling a group of requests together.
    pub fn next_scope(&self) -> ArtworkScope {
        ArtworkScope(self.shared.next_scope_id.fetch_add(1, Ordering::Relaxed))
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
            disk_tier: DiskCacheTier::Persistent,
            cache_in_memory: true,
            scope: None,
            on_done,
        });
    }

    /// Like [`Self::request_sized`], using the persistent disk cache and in-flight deduplication
    /// without retaining a duplicate copy in the loader's memory cache (Layer 2 tiles/icons).
    pub fn request_without_memory_cache(
        &self,
        request: ArtworkRequest<'_>,
        on_done: ArtworkCallback,
    ) {
        self.enqueue(JobSpec {
            raw_url: request.raw_url,
            size: request.size,
            headers: request.headers,
            disk_tier: DiskCacheTier::Persistent,
            cache_in_memory: false,
            scope: None,
            on_done,
        });
    }

    /// Like [`Self::request_without_memory_cache`], tagged with `scope` for Layer 2 persistent
    /// scoped surfaces (such as the Home hero preview).
    pub fn request_scoped_without_memory_cache(
        &self,
        request: ArtworkRequest<'_>,
        scope: ArtworkScope,
        on_done: ArtworkCallback,
    ) {
        self.enqueue(JobSpec {
            raw_url: request.raw_url,
            size: request.size,
            headers: request.headers,
            disk_tier: DiskCacheTier::Persistent,
            cache_in_memory: false,
            scope: Some(scope),
            on_done,
        });
    }

    /// Scoped request backed exclusively by the Layer 3 ephemeral disk tier (`details_artwork/`),
    /// never writing to Layer 2's persistent `<data>/artwork/` cache and never caching in RAM.
    pub fn request_scoped_ephemeral_disk(
        &self,
        request: ArtworkRequest<'_>,
        scope: ArtworkScope,
        on_done: ArtworkCallback,
    ) {
        self.enqueue(JobSpec {
            raw_url: request.raw_url,
            size: request.size,
            headers: request.headers,
            disk_tier: DiskCacheTier::Ephemeral,
            cache_in_memory: false,
            scope: Some(scope),
            on_done,
        });
    }

    /// Activates a fresh Layer 3 ephemeral disk epoch (called when opening a new Details page).
    pub fn begin_ephemeral_session(&self) -> u64 {
        self.shared.ephemeral.open_session()
    }

    /// Marks the Layer 3 ephemeral disk tier inactive synchronously (zero disk I/O), preventing
    /// any in-flight Details worker from writing files back after Details closes.
    pub fn begin_ephemeral_clear(&self) -> u64 {
        self.shared.ephemeral.begin_clear()
    }

    /// Deletes every ephemeral disk file outside the currently active epoch (or all files when
    /// inactive). Safe to run on a background thread concurrently with a new Details session.
    pub fn finish_ephemeral_clear(&self) -> usize {
        self.shared.ephemeral.finish_clear()
    }

    /// Synchronously invalidates and removes every file in the Layer 3 ephemeral disk tier.
    pub fn clear_ephemeral_cache(&self) -> usize {
        self.shared.ephemeral.clear_all()
    }

    /// Like [`Self::request`], but never reads or writes any disk cache.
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

    /// Like [`Self::request_sized`], without touching any disk cache.
    pub fn request_ephemeral_sized(&self, request: ArtworkRequest<'_>, on_done: ArtworkCallback) {
        self.enqueue(JobSpec {
            raw_url: request.raw_url,
            size: request.size,
            headers: request.headers,
            disk_tier: DiskCacheTier::None,
            cache_in_memory: true,
            scope: None,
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
        let cancelled = self.shared.lock_state().cancel_all_pending();
        answer_cancelled(cancelled)
    }

    /// Cancels every queued or in-flight waiter tagged with `scope`, answering each once with
    /// [`ArtworkError::Cancelled`] while leaving other scopes and unscoped requests untouched.
    pub fn cancel_scope(&self, scope: ArtworkScope) -> usize {
        let cancelled = self.shared.lock_state().cancel_scope(scope);
        let count = answer_cancelled(cancelled);
        if count > 0 {
            tracing::debug!(
                scope = scope.id(),
                cancelled = count,
                "cancelled scoped artwork requests"
            );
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
        let waiter = Waiter {
            scope: spec.scope,
            cache_in_memory: spec.cache_in_memory,
            on_done: spec.on_done,
        };
        if let Err(waiter) = state.coalesce_waiter(&key, waiter, spec.disk_tier) {
            let ephemeral_epoch = (spec.disk_tier == DiskCacheTier::Ephemeral)
                .then(|| self.shared.ephemeral.current_epoch())
                .flatten();
            let job = Job {
                id: 0,
                url,
                key,
                size: spec.size,
                headers: spec.headers,
                disk_tier: spec.disk_tier,
                ephemeral_epoch,
            };
            state.queue_job(job, waiter);
            drop(state);
            self.shared.work_ready.notify_one();
        }
    }

    /// Stops the workers; every request still waiting is answered with [`ArtworkError::ShutDown`].
    pub fn shutdown(&self) {
        let waiting = self.shared.lock_state().close_and_drain();
        self.shared.work_ready.notify_all();
        for on_done in waiting {
            on_done(Err(ArtworkError::ShutDown));
        }
    }

    /// Worker threads still running (they end shortly after [`Self::shutdown`]).
    pub fn live_workers(&self) -> usize {
        self.shared.live_workers.load(Ordering::SeqCst)
    }

    /// Queued jobs and active waiter entries (test diagnostics).
    #[cfg(test)]
    pub(crate) fn pending_counts(&self) -> (usize, usize) {
        self.shared.lock_state().pending_counts()
    }

    /// Number of image decodes executed by workers (test diagnostics).
    #[cfg(test)]
    pub(crate) fn decode_count(&self) -> usize {
        self.shared.decode_count.load(Ordering::Relaxed)
    }

    /// Decoded bytes currently retained in `MemoryCache` (test diagnostics).
    #[cfg(test)]
    pub(crate) fn memory_used_bytes(&self) -> usize {
        self.shared.lock_memory().used_bytes()
    }
}

impl Drop for ArtworkLoader {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn answer_cancelled(callbacks: Vec<ArtworkCallback>) -> usize {
    let count = callbacks.len();
    for on_done in callbacks {
        on_done(Err(ArtworkError::Cancelled));
    }
    count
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

fn run_worker(shared: &Shared) {
    while let Some(job) = next_job(shared) {
        let result = artwork_load::load(shared, &job);
        let waiters = {
            let mut state = shared.lock_state();
            let Some((callbacks, should_cache)) = state.take_finished(&job.key, job.id) else {
                continue;
            };
            if should_cache {
                if let Ok(artwork) = &result {
                    shared
                        .lock_memory()
                        .insert(job.key.clone(), Arc::clone(artwork));
                }
            }
            callbacks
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
