//! Asynchronous data-only Layer 2 (`N-1`) warm-up triggered when exiting Layer 4 back to Layer 3.
//!
//! Reads the suspended Main-page snapshot from `page_cache` (or bookmarks from SQLite for Library)
//! on a worker thread and populates `Session` vectors + Slint `ModelRc` **without** hydrating any
//! decoded pixels while Layer 3 covers the screen. Guarded by [`RequestKind::PagePreload`] so
//! binge loops (`4 -> 3 -> 4`), early Back (`4 -> 3 -> 2`), tab switches, or invalidations cancel
//! or discard stale preload replies with zero wasted work.

use core_model::{Bookmark, WatchProgress};
use page_cache::PageId;

use crate::background_work::spawn_work;
use crate::layer_stack::{active_layer_of, ActiveLayer, Layer2Residency, MainTab};
use crate::posters::posters_from_bookmarks;
use crate::request_tickets::RequestKind;
use crate::ui_events::UiEvent;
use crate::CloudStream;

use super::bridge_context::BridgeContext;
use super::catalog_events::apply_continue_watching_data;
use super::layer_restore::{
    apply_browse_snapshot_data, apply_home_snapshot_data, apply_search_snapshot_data,
    apply_settings_snapshot_data,
};
use super::layer_snapshots::{
    BrowsePageSnapshot, HomePageSnapshot, SearchPageSnapshot, SettingsPageSnapshot,
};

/// Suspended Home snapshot paired with fresh Continue-watching rows loaded off the UI thread.
#[derive(Debug)]
pub(crate) struct HomePreload {
    pub(crate) snapshot: HomePageSnapshot,
    pub(crate) continue_watching: Option<Vec<WatchProgress>>,
}

/// A suspended Layer 2 snapshot loaded on a background worker for data-only warm-up.
#[derive(Debug)]
pub(crate) enum PreloadedMainTab {
    Home(HomePreload),
    Browse(BrowsePageSnapshot),
    Search(SearchPageSnapshot),
    Library(Vec<Bookmark>),
    Settings(SettingsPageSnapshot),
}

impl PreloadedMainTab {
    pub(crate) fn tab(&self) -> MainTab {
        match self {
            Self::Home(_) => MainTab::Home,
            Self::Browse(_) => MainTab::Browse,
            Self::Search(_) => MainTab::Search,
            Self::Library(_) => MainTab::Library,
            Self::Settings(_) => MainTab::Settings,
        }
    }
}

/// Starts a cancellable background read to warm `tab`'s metadata into RAM (`DataOnly`) while
/// Layer 3 (`Details`) is foreground after exiting Layer 4 (`Video-player`).
pub(crate) fn preload_main_tab_async(ctx: &BridgeContext, tab: MainTab) {
    if ctx.session.borrow().layer2_residency != Layer2Residency::Suspended {
        return;
    }
    let ticket = ctx.issue_ticket(RequestKind::PagePreload);
    let services = ctx.owned_services();
    let sender = ctx.sender();
    spawn_work("warm-layer2", move || {
        let preloaded = load_tab_snapshot(&services, tab);
        if let Some(payload) = preloaded {
            sender.send(UiEvent::PagePreloaded(ticket, Box::new(payload)));
        }
    });
}

fn load_tab_snapshot(
    services: &app_services::UiServices,
    tab: MainTab,
) -> Option<PreloadedMainTab> {
    match tab {
        MainTab::Home => services
            .page_cache
            .load::<HomePageSnapshot>(PageId::Home)
            .map(|snapshot| {
                let continue_watching = services.library.continue_watching().ok();
                PreloadedMainTab::Home(HomePreload {
                    snapshot,
                    continue_watching,
                })
            }),
        MainTab::Browse => services
            .page_cache
            .load::<BrowsePageSnapshot>(PageId::Browse)
            .map(PreloadedMainTab::Browse),
        MainTab::Search => services
            .page_cache
            .load::<SearchPageSnapshot>(PageId::Search)
            .map(PreloadedMainTab::Search),
        MainTab::Library => services
            .library
            .bookmarks()
            .ok()
            .map(PreloadedMainTab::Library),
        MainTab::Settings => services
            .page_cache
            .load::<SettingsPageSnapshot>(PageId::Settings)
            .map(PreloadedMainTab::Settings),
    }
}

/// Applies a completed background warm-up only if Layer 3 (`Details`) is still active directly
/// over `preloaded.tab()` and Layer 2 is still `Suspended`. Never decodes or pins any artwork.
pub(crate) fn apply_preloaded_page(
    ctx: &BridgeContext,
    ui: &CloudStream,
    preloaded: PreloadedMainTab,
) {
    let tab = preloaded.tab();
    let layer = active_layer_of(
        ui.get_player_open(),
        !ui.get_details_title().is_empty(),
        ui.get_tab(),
    );
    if layer != (ActiveLayer::Details { under: tab }) {
        tracing::debug!(?tab, ?layer, "discarded Layer 2 preload: layer changed");
        return;
    }
    if ctx.session.borrow().layer2_residency != Layer2Residency::Suspended {
        return;
    }
    let applied = match preloaded {
        PreloadedMainTab::Home(home) => {
            let applied = apply_home_snapshot_data(ctx, ui, home.snapshot);
            if applied {
                if let Some(list) = home.continue_watching {
                    apply_continue_watching_data(ui, &list);
                }
            }
            applied
        }
        PreloadedMainTab::Browse(snap) => apply_browse_snapshot_data(ctx, ui, snap),
        PreloadedMainTab::Search(snap) => apply_search_snapshot_data(ctx, ui, snap),
        PreloadedMainTab::Library(bookmarks) => {
            ui.set_library_items(posters_from_bookmarks(&bookmarks));
            true
        }
        PreloadedMainTab::Settings(snap) => {
            apply_settings_snapshot_data(ctx, ui, snap);
            true
        }
    };
    if applied {
        ctx.session.borrow_mut().layer2_residency = Layer2Residency::DataOnly(tab);
        tracing::debug!(?tab, "warmed Layer 2 metadata (DataOnly) behind Details");
    }
}
