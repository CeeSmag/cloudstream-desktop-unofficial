//! Ordered, non-blocking disk cache for Layer 2 Main-page snapshots.
//!
//! [`PageCache::save`] and [`PageCache::invalidate`] never perform filesystem I/O on the caller's
//! thread: they record a generation-tagged pending operation and wake a dedicated background
//! writer thread. [`PageCache::load`] checks the pending slot first and waits only if that exact
//! page is mid-flush, guaranteeing zero UI frame hitches and zero stale reads under rapid tab
//! switching.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;

use serde::de::DeserializeOwned;
use serde::Serialize;

use crate::page_cache_io::{
    decode_snapshot, encode_snapshot, read_snapshot, remove_files_except, remove_page_file,
    write_atomic,
};

/// Default maximum serialized snapshot size per Main-page (8 MiB).
pub const DEFAULT_MAX_SNAPSHOT_BYTES: usize = 8 * 1024 * 1024;

/// Which Layer 2 Main-page owns a cached snapshot file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PageId {
    /// Home shelves, hero preview metadata, expanded shelf, or live guide channels.
    Home,
    /// Browse catalog items and active kind.
    Browse,
    /// Search query, scope, status message, and hits.
    Search,
    /// Settings repositories and available plugin catalog.
    Settings,
}

impl PageId {
    /// All pages managed by [`PageCache`].
    pub const ALL: [PageId; 4] = [
        PageId::Home,
        PageId::Browse,
        PageId::Search,
        PageId::Settings,
    ];

    pub(crate) fn file_name(self) -> &'static str {
        match self {
            PageId::Home => "home.json",
            PageId::Browse => "browse.json",
            PageId::Search => "search.json",
            PageId::Settings => "settings.json",
        }
    }
}

/// Error returned when a page snapshot cannot be encoded or exceeds the size limit.
#[derive(Debug, thiserror::Error)]
pub enum PageCacheError {
    /// JSON serialization failed.
    #[error("cannot encode {page:?} page snapshot: {source}")]
    Encode {
        /// Page being serialized.
        page: PageId,
        /// Underlying serde_json error.
        #[source]
        source: serde_json::Error,
    },
    /// Serialized snapshot exceeded the configured byte ceiling.
    #[error("{page:?} page snapshot ({bytes} bytes) exceeds limit ({max_bytes} bytes)")]
    TooLarge {
        /// Page that exceeded the limit.
        page: PageId,
        /// Serialized byte length.
        bytes: usize,
        /// Maximum allowed bytes.
        max_bytes: usize,
    },
}

enum PendingOp {
    Write { generation: u64, bytes: Vec<u8> },
    Invalidate { generation: u64 },
}

struct CacheState {
    pending: HashMap<PageId, PendingOp>,
    generations: HashMap<PageId, u64>,
    in_flight: Option<(PageId, u64)>,
    closed: bool,
}

impl CacheState {
    fn new() -> Self {
        Self {
            pending: HashMap::new(),
            generations: HashMap::new(),
            in_flight: None,
            closed: false,
        }
    }

    fn next_generation(&mut self, page: PageId) -> u64 {
        let entry = self.generations.entry(page).or_insert(0);
        *entry += 1;
        *entry
    }
}

struct Shared {
    dir: PathBuf,
    max_bytes: usize,
    state: Mutex<CacheState>,
    cv: Condvar,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, CacheState> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn wait_while_in_flight<'a>(
        &'a self,
        mut state: MutexGuard<'a, CacheState>,
        page: Option<PageId>,
    ) -> MutexGuard<'a, CacheState> {
        while let Some((active_page, _)) = state.in_flight {
            if page.is_some_and(|wanted| wanted != active_page) {
                break;
            }
            state = self.cv.wait(state).unwrap_or_else(PoisonError::into_inner);
        }
        state
    }
}

/// Non-blocking atomic disk cache for suspended Layer 2 Main-pages.
pub struct PageCache {
    shared: Arc<Shared>,
    writer: Mutex<Option<JoinHandle<()>>>,
}

impl PageCache {
    /// Creates a page cache stored under `dir` with [`DEFAULT_MAX_SNAPSHOT_BYTES`].
    pub fn new(dir: PathBuf) -> Self {
        Self::with_max_bytes(dir, DEFAULT_MAX_SNAPSHOT_BYTES)
    }

    /// Creates a page cache stored under `dir` with a custom per-page `max_bytes` limit.
    pub fn with_max_bytes(dir: PathBuf, max_bytes: usize) -> Self {
        let shared = Arc::new(Shared {
            dir,
            max_bytes,
            state: Mutex::new(CacheState::new()),
            cv: Condvar::new(),
        });
        let writer = start_writer(Arc::clone(&shared));
        Self {
            shared,
            writer: Mutex::new(writer),
        }
    }

    /// Serializes `payload` and queues an atomic disk write on the background writer thread.
    /// Never blocks on filesystem I/O.
    pub fn save<T: Serialize>(&self, page: PageId, payload: &T) -> Result<(), PageCacheError> {
        let bytes = encode_snapshot(page, payload, self.shared.max_bytes)?;
        let mut state = self.shared.lock();
        if state.closed {
            return Ok(());
        }
        let generation = state.next_generation(page);
        state
            .pending
            .insert(page, PendingOp::Write { generation, bytes });
        self.shared.cv.notify_all();
        Ok(())
    }

    /// Loads the latest snapshot for `page`, serving straight from an unflushed pending write if
    /// present, or from disk once any in-flight flush for `page` completes.
    pub fn load<T: DeserializeOwned>(&self, page: PageId) -> Option<T> {
        let mut state = self.shared.lock();
        if let Some(op) = state.pending.get(&page) {
            return match op {
                PendingOp::Write { bytes, .. } => decode_snapshot(bytes, self.shared.max_bytes),
                PendingOp::Invalidate { .. } => None,
            };
        }
        state = self.shared.wait_while_in_flight(state, Some(page));
        if let Some(op) = state.pending.get(&page) {
            return match op {
                PendingOp::Write { bytes, .. } => decode_snapshot(bytes, self.shared.max_bytes),
                PendingOp::Invalidate { .. } => None,
            };
        }
        let result = read_snapshot(&self.shared.dir, page, self.shared.max_bytes);
        drop(state);
        result
    }

    /// Marks `page` invalid immediately and queues background deletion of its snapshot file.
    pub fn invalidate(&self, page: PageId) {
        let mut state = self.shared.lock();
        if state.closed {
            return;
        }
        let generation = state.next_generation(page);
        state
            .pending
            .insert(page, PendingOp::Invalidate { generation });
        self.shared.cv.notify_all();
    }

    /// Synchronously waits for any in-flight write, drops all pending writes, and deletes every
    /// cached page file from disk (called on startup hygiene and manual storage cleanup).
    pub fn clear_all(&self) -> usize {
        self.clear_pages(None)
    }

    /// Like [`Self::clear_all`], keeping the snapshot of `kept` (start-up keeps the last session's
    /// Home, which is shown until the fresh one arrives).
    pub fn clear_except(&self, kept: PageId) -> usize {
        self.clear_pages(Some(kept))
    }

    fn clear_pages(&self, kept: Option<PageId>) -> usize {
        let is_cleared = |page: &PageId| Some(*page) != kept;
        let mut state = self.shared.lock();
        state.pending.retain(|page, _| !is_cleared(page));
        for page in PageId::ALL.into_iter().filter(is_cleared) {
            state.next_generation(page);
        }
        state = self.shared.wait_while_in_flight(state, None);
        state.pending.retain(|page, _| !is_cleared(page));
        let removed = remove_files_except(&self.shared.dir, kept.map(PageId::file_name));
        drop(state);
        if removed > 0 {
            tracing::info!(removed, ?kept, "cleared Layer 2 page cache snapshots");
        }
        removed
    }

    /// Waits until all queued writes and invalidations have been flushed to disk.
    pub fn flush(&self) {
        let mut state = self.shared.lock();
        while !state.pending.is_empty() || state.in_flight.is_some() {
            state = self
                .shared
                .cv
                .wait(state)
                .unwrap_or_else(PoisonError::into_inner);
        }
    }
}

impl Drop for PageCache {
    fn drop(&mut self) {
        {
            let mut state = self.shared.lock();
            state.closed = true;
            self.shared.cv.notify_all();
        }
        if let Some(handle) = self
            .writer
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take()
        {
            let _ignored = handle.join();
        }
    }
}

fn start_writer(shared: Arc<Shared>) -> Option<JoinHandle<()>> {
    match std::thread::Builder::new()
        .name("page-cache-writer".into())
        .spawn(move || run_writer(&shared))
    {
        Ok(handle) => Some(handle),
        Err(error) => {
            tracing::error!(%error, "could not start page cache writer thread");
            None
        }
    }
}

fn run_writer(shared: &Shared) {
    while let Some((page, op)) = take_next_op(shared) {
        match op {
            PendingOp::Write { generation, bytes } => {
                write_atomic(&shared.dir, page, generation, &bytes);
            }
            PendingOp::Invalidate { .. } => {
                remove_page_file(&shared.dir, page);
            }
        }
        let mut state = shared.lock();
        state.in_flight = None;
        shared.cv.notify_all();
    }
}

fn take_next_op(shared: &Shared) -> Option<(PageId, PendingOp)> {
    let mut state = shared.lock();
    loop {
        if let Some(&page) = state.pending.keys().next() {
            let op = state.pending.remove(&page)?;
            let generation = match &op {
                PendingOp::Write { generation, .. } | PendingOp::Invalidate { generation } => {
                    *generation
                }
            };
            state.in_flight = Some((page, generation));
            return Some((page, op));
        }
        if state.closed {
            return None;
        }
        state = shared
            .cv
            .wait(state)
            .unwrap_or_else(PoisonError::into_inner);
    }
}
