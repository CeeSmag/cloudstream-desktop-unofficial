//! Serializable metadata snapshots for suspended Layer 2 Main-pages (`page_cache`).
//!
//! Snapshots hold only lightweight metadata (titles, URLs, provider payloads, pagination state)
//! and **zero** decoded pixels or Slint models so inactive tabs occupy 0 RAM while restoring
//! cleanly from `<data>/cache/pages/*.json` + `<data>/artwork/` on return.

use std::collections::HashMap;

use app_services::{BrowseItem, PluginHit};
use core_model::{RepositoryEntry, SearchResult};
use serde::{Deserialize, Serialize};

use super::home_loading::HomeShelf;
use super::home_preview_item::HomePreviewItem;
use super::title_search::SearchSummary;

/// Lightweight metadata snapshot of the Home hero preview carousel.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub(crate) struct HomePreviewSnapshot {
    pub(crate) provider: String,
    pub(crate) candidates: Vec<SearchResult>,
    pub(crate) next_candidate: usize,
    pub(crate) slides: Vec<HomePreviewItem>,
    pub(crate) current: usize,
}

/// Serializable snapshot of Layer 2 Home (either poster shelves or Live TV Guide).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub(crate) struct HomePageSnapshot {
    pub(crate) provider: String,
    pub(crate) is_live_guide: bool,
    pub(crate) shelves: Vec<HomeShelf>,
    pub(crate) preview: HomePreviewSnapshot,
    pub(crate) live_guide_provider: String,
    pub(crate) live_guide_group: usize,
    pub(crate) live_guide_search: String,
}

/// Serializable snapshot of Layer 2 Browse.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub(crate) struct BrowsePageSnapshot {
    pub(crate) kind: String,
    pub(crate) items: Vec<BrowseItem>,
    pub(crate) page: u32,
    pub(crate) total_pages: u32,
    pub(crate) message: String,
}

/// Serializable snapshot of Layer 2 Search.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub(crate) struct SearchPageSnapshot {
    pub(crate) query: String,
    pub(crate) scope_provider: String,
    pub(crate) summary: Option<SearchSummary>,
    pub(crate) message: String,
}

/// Serializable snapshot of Layer 2 Settings (Extensions repositories & catalog).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub(crate) struct SettingsPageSnapshot {
    pub(crate) repositories: Vec<RepositoryEntry>,
    pub(crate) available: Vec<PluginHit>,
    pub(crate) installed_times: HashMap<String, i64>,
    pub(crate) not_video_hidden: usize,
}
