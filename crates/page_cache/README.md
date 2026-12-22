# `page_cache`

Non-blocking atomic disk cache for suspended Layer 2 Main-page snapshots (`<data>/cache/pages/*.json`).

## Purpose
When the viewer leaves a Layer 2 Main-page (`Home`, `Browse`, `Search`, or `Settings`) for another Main-page or opens Layer 3 (`Details`) / Layer 4 (`Video-player`), the UI serializes the page's lightweight metadata snapshot into `PageCache` and drops all of that page's live RAM structures and decoded pixel buffers immediately. Returning to the page restores its metadata from disk without a network refetch, while startup hygiene (`clear_except(PageId::Home)`) clears every other page. The last session's Home is kept on purpose: the next launch shows it until the provider's fresh Home is there. `clear_all` (storage cleanup) removes it too.

## Layout
- `src/lib.rs`: Public exports (`PageCache`, `PageId`, `PageCacheError`, `DEFAULT_MAX_SNAPSHOT_BYTES`).
- `src/page_cache.rs`: Ordered single-writer queue, pending-write slot for zero-hitch UI saves and race-free immediate loads, generation-guarded invalidation, and clean `Drop` shutdown.
- `src/page_cache_io.rs`: Versioned JSON envelope, bounded read/write, atomic `.tmp` -> `.json` rename, and safe corrupt-file recovery.
- `src/page_cache_tests.rs`: Round-trip, corruption, schema-mismatch, size-cap, deterministic pending-load, and multi-thread stress race tests.
