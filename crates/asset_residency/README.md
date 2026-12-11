# asset_residency

Which decoded assets (posters, icons, artwork) stay in memory. Pure and generic: no I/O, no
logging, no UI types; the UI wraps it (`ui_slint::bridge::asset_store`).

## Rule

- A **holder** is one view (a list, a band, a page). It says which keys it shows;
  `ResidencyCache::reconcile(holder, keys)` replaces its set and returns the keys still to load.
- An asset some holder shows is **held** and never evicted.
- An asset no holder shows goes to the **pool**, which keeps at most its budget, least recently
  used out first. A pool of 0 frees an asset the moment its last holder lets go (`memory_budget`
  sets the pool per PC tier: `image_pool_mib`).
- `insert` stores a finished load only while some holder still wants it, so a load that finishes
  after its view moved on is dropped. At most `MAX_ENTRIES` assets are kept.
- A view that opens and closes holds a **lease** (`SharedResidency::lease` -> `ViewLeases`,
  `#[must_use]`): dropping it lets go of everything it shows. Each lease has a generation, so a
  late end of an older lease never touches a newer one.

## Parts

- `residency_cache.rs`: `ResidencyCache<K, H, V: Weighed>`, the rule above (single-threaded).
- `shared_residency.rs`: `SharedResidency` (the cache behind a `Mutex`, `with(|cache| ...)`) and
  `ViewLeases`. Lock order: cache, then pending lease ends. A lease dropped while its thread
  holds the cache leaves its end pending; every `with` applies pending ends before and after
  its action.
- `viewport_window.rs`: which items of a scroll area to load (`hydrate`) and to keep (`keep`).
- `load_order.rs`: `nearest_centre_last`, the request order for a newest-first loader.

## Invariants

- Held assets are never evicted; pooled bytes never exceed the pool budget.
- Byte and holder counts always equal a recount from scratch (`check_invariants`, tests).
- Never call anything that waits (I/O, loaders, UI callbacks) inside `with`.

## Test

`cargo test -p asset_residency`: unit tests per module and race tests (`shared_residency_tests.rs`:
8-thread stress with a deadlock deadline, deterministic interleavings of lease ends and late loads).
