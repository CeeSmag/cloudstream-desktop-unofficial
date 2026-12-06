//! Canonical 4-layer lifecycle controller coordinating RAM and disk-cache transitions across:
//! - Layer 2 (`Main-pages`: Home, Browse, Search, Library, Settings)
//! - Layer 3 (`Details-page`)
//! - Layer 4 (`Video-player`)

use page_cache::PageId;

use crate::layer_stack::{active_layer_of, is_main_tab_foreground, ActiveLayer, MainTab};
use crate::CloudStream;

use super::artwork_suspend::{resume_active_screen_artwork, suspend_background_artwork};
use super::bridge_context::BridgeContext;
use super::layer_restore::restore_main_tab;
use super::layer_suspend::suspend_main_tab;

/// True only when `target` is the foreground Layer 2 Main-page (no Details or Player above it).
pub(crate) fn is_tab_foreground(ui: &CloudStream, target: MainTab) -> bool {
    is_main_tab_foreground(
        ui.get_player_open(),
        !ui.get_details_title().is_empty(),
        ui.get_tab(),
        target,
    )
}

/// Switches from `from_tab` (or closed Layer 3 Details) to `to_tab`: suspends the departing
/// Main-page to `page_cache` and drops its RAM, then restores only the entering Main-page.
pub(crate) fn transition_tab(
    ctx: &BridgeContext,
    ui: &CloudStream,
    from_tab: i32,
    was_details: bool,
) {
    let from = MainTab::from_index(from_tab);
    let to = MainTab::from_index(ui.get_tab());
    if !was_details && from != to {
        suspend_main_tab(ctx, ui, from);
    }
    if was_details || from != to {
        restore_main_tab(ctx, ui, to);
    }
}

/// Called when Layer 3 (`Details-page`) opens over the current Layer 2 Main-page: suspends the
/// underlying Main-page to `page_cache` and drops its RAM + unpinned pixels immediately.
pub(crate) fn on_layer3_enter(ctx: &BridgeContext, ui: &CloudStream) {
    let under = MainTab::from_index(ui.get_tab());
    suspend_main_tab(ctx, ui, under);
}

/// Called after Layer 3 (`Details-page`) finishes tearing down: restores the underlying Layer 2
/// Main-page from `page_cache` (or SQLite) and hydrates only its visible viewport.
pub(crate) fn on_layer3_exit_to_main(ctx: &BridgeContext, ui: &CloudStream) {
    let under = MainTab::from_index(ui.get_tab());
    restore_main_tab(ctx, ui, under);
}

/// Called when Layer 4 (`Video-player`) opens:
/// - Over Layer 3 (`Details`): suspends Details RAM artwork (keeping Details ephemeral disk tier).
/// - Over Layer 2 (`Home LiveGuide`): suspends Home to `page_cache` and drops Home RAM too.
pub(crate) fn on_layer4_enter(ctx: &BridgeContext, ui: &CloudStream) {
    let details_open = !ui.get_details_title().is_empty();
    if !details_open {
        let under = MainTab::from_index(ui.get_tab());
        suspend_main_tab(ctx, ui, under);
    }
    suspend_background_artwork(ctx, ui);
}

/// Called after Layer 4 (`Video-player`) exits and clears all player RAM + disk caches:
/// - Returns to Layer 3 (`Details`) if Details is open (resuming from ephemeral Details cache).
/// - Returns to Layer 2 (`Main`) if Live TV skipped Details (restoring Home from `page_cache`).
pub(crate) fn on_layer4_exit(ctx: &BridgeContext, ui: &CloudStream) {
    match active_layer_of(false, !ui.get_details_title().is_empty(), ui.get_tab()) {
        ActiveLayer::Details { .. } => resume_active_screen_artwork(ctx, ui),
        ActiveLayer::Main(tab) => restore_main_tab(ctx, ui, tab),
        ActiveLayer::Player { .. } => {}
    }
}

/// Marks a Layer 2 Main-page's cached disk snapshot stale (e.g. provider change, Refresh Home,
/// extension install/uninstall).
pub(crate) fn invalidate_page(ctx: &BridgeContext, page: PageId) {
    ctx.services.page_cache.invalidate(page);
}

#[cfg(test)]
#[path = "layer_lifecycle_tests.rs"]
mod tests;
