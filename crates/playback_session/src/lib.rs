//! Finds and checks streams without a WebView shell.
//!
//! Searches provider links, probes candidates with [`app_services::StreamChecker`], waits for a
//! full search and check (or skip / time cap), then plays the **best** working stream (largest file
//! matching the viewer's preferred resolution, with `link_rank` as tie-breaker). Fresh TitleCache
//! seeds matching the preferred resolution can still start at once; stale seeds get a short probe
//! window first.
#![forbid(unsafe_code)]

mod ask_again;
mod check_pool;
mod checked_open;
mod load_focus;
mod open_gate;
mod open_run;
mod open_seeds;
mod open_types;
mod session;
mod subtitle_budget;
mod subtitle_priority;

pub use ask_again::{ask_again, SourcesAnswer, SourcesToAsk};
pub use checked_open::{check_and_pick, open_with, OpenTarget};
pub use load_focus::LoadFocus;
pub use open_gate::{best_source, SeekPolicy};
pub use open_types::{
    cached_title_from_open, save_open_kept, title_key, CheckedOpen, OpenCache, OpenError,
    OpenHooks, OpenProgress,
};
pub use session::{
    refresh_sources, run_open, LiveSources, OpenControl, OpenRequest, RefreshRequest,
};
pub use subtitle_budget::{
    language_shares, matches_subtitle_label, subtitle_rank, QueueBudget, MAX_RESERVE_PER_LANGUAGE,
    MAX_SUBTITLE_DOWNLOADS, PREFERRED_READY_PER_LANGUAGE, ROOM_FOR_MISSING_LANGUAGE,
};
pub use subtitle_priority::{CheckPriority, SUBTITLE_PRIORITY_GRACE};
