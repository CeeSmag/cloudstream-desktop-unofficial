//! Which decoded assets stay in memory: the ones a view shows, plus a recently-used pool of a set
//! size. Pure and generic: no I/O, no logging, no UI types. See `README.md` and `docs/MEMORY.md`.
#![forbid(unsafe_code)]

mod load_order;
mod residency_cache;
mod shared_residency;
mod viewport_window;

pub use load_order::{nearest_centre_last, nearest_centre_last_by};
pub use residency_cache::{ResidencyCache, Weighed, MAX_ENTRIES};
pub use shared_residency::{SharedResidency, ViewLeases};
pub use viewport_window::{
    compute_window, is_top_band_visible, row_window_to_items, ViewportMetrics, WindowBounds,
};
