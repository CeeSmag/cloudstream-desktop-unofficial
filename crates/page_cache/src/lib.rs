//! Session-scoped, non-blocking atomic disk cache for suspended Layer 2 Main-page snapshots.
#![forbid(unsafe_code)]

mod page_cache;
mod page_cache_io;
#[cfg(test)]
mod page_cache_tests;

pub use page_cache::{PageCache, PageCacheError, PageId, DEFAULT_MAX_SNAPSHOT_BYTES};
