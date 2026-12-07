//! Canonical 4-layer sliding-window (`N + N-1`) lifecycle controller coordinating RAM and
//! disk-cache transitions across:
//! - Layer 2 (`Main-pages`: Home, Browse, Search, Library, Settings)
//! - Layer 3 (`Details-page`)
//! - Layer 4 (`Video-player`)

use app_services::PlaybackKind;
use page_cache::PageId;

use crate::layer_stack::{
    active_layer_of, is_main_tab_foreground, plan_layer3_exit, plan_layer4_enter, plan_tab_switch,
    ActiveLayer, Layer2Residency, Layer3ExitAction, Layer4EnterAction, MainTab,
};
use crate::request_tickets::RequestKind;
use crate::CloudStream;

use super::artwork_suspend::{resume_active_screen_artwork, suspend_background_artwork};
use super::bridge_context::BridgeContext;
use super::layer_preload::preload_main_tab_async;
use super::layer_restore::{restore_main_tab, resume_warm_main_tab};
use super::layer_suspend::{drop_tab_ram_without_saving, suspend_main_tab};

/// True only when `target` is the foreground Layer 2 Main-page (no Details or Player above it).
pub(crate) fn is_tab_foreground(ui: &CloudStream, target: MainTab) -> bool {
    is_main_tab_foreground(
        ui.get_player_open(),
        !ui.get_details_title().is_empty(),
        ui.get_tab(),
        target,
    )
}

/// Records that `tab` currently owns foreground Layer 2 RAM (`Full`).
pub(crate) fn mark_tab_resident_full(ctx: &BridgeContext, tab: MainTab) {
    ctx.session.borrow_mut().layer2_residency = Layer2Residency::Full(tab);
}

/// Switches from `from_tab` (or closed Layer 3 Details) to `to_tab`: suspends any departing warm
/// Main-page to `page_cache` and drops its RAM, then restores or resumes only the entering tab.
pub(crate) fn transition_tab(
    ctx: &BridgeContext,
    ui: &CloudStream,
    from_tab: i32,
    was_details: bool,
) {
    ctx.session
        .borrow_mut()
        .tickets
        .cancel(RequestKind::PagePreload);
    let from = MainTab::from_index(from_tab);
    let to = MainTab::from_index(ui.get_tab());
    let residency = ctx.session.borrow().layer2_residency;
    let plan = plan_tab_switch(residency, from, to, was_details);
    let suspend_tab = plan
        .suspend
        .or_else(|| (from != to && !was_details).then_some(from));
    if let Some(tab) = suspend_tab {
        suspend_main_tab(ctx, ui, tab);
    }
    if let Some(action) = plan.restore {
        execute_layer2_restore(ctx, ui, action);
    }
}

/// Called when Layer 3 (`Details-page`) opens over the current Layer 2 Main-page: keeps the
/// immediate parent Layer 2 (`N-1`) warm in RAM so `Details -> Back` is instantaneous.
pub(crate) fn on_layer3_enter(ctx: &BridgeContext, _ui: &CloudStream) {
    ctx.session
        .borrow_mut()
        .tickets
        .cancel(RequestKind::PagePreload);
}

/// Called after Layer 3 (`Details-page`) finishes tearing down: reuses warm Layer 2 RAM if still
/// resident (`Full` or `DataOnly`), otherwise restores synchronously from `page_cache`.
pub(crate) fn on_layer3_exit_to_main(ctx: &BridgeContext, ui: &CloudStream) {
    ctx.session
        .borrow_mut()
        .tickets
        .cancel(RequestKind::PagePreload);
    let under = MainTab::from_index(ui.get_tab());
    let residency = ctx.session.borrow().layer2_residency;
    execute_layer2_restore(ctx, ui, plan_layer3_exit(residency, under));
}

/// Called when Layer 4 (`Video-player`) opens:
/// - Normal VOD over Layer 3 (`Details`): suspends Layer 2 (`N-2`) to `page_cache` (0 RAM), keeps
///   Layer 3 (`N-1`) metadata warm in RAM + ephemeral disk cache, and drops decoded pixels to 0.
/// - Trailer over Layer 3 (`Details` over `Home`): keeps `Home` warm in RAM (`DataOnly`, never
///   suspended to `page_cache`) while still dropping decoded pixels to 0 for `libmpv`.
/// - Live TV over Layer 2 (`Home LiveGuide`): keeps LiveGuide (`N-1`) metadata warm (`DataOnly`)
///   while dropping decoded channel logo pixels to 0 for `libmpv`.
pub(crate) fn on_layer4_enter(ctx: &BridgeContext, ui: &CloudStream) {
    ctx.session
        .borrow_mut()
        .tickets
        .cancel(RequestKind::PagePreload);
    let details_open = !ui.get_details_title().is_empty();
    let under = MainTab::from_index(ui.get_tab());
    let is_trailer = ctx
        .session
        .borrow()
        .target
        .as_ref()
        .is_some_and(|item| item.kind == PlaybackKind::Trailer);
    let action = plan_layer4_enter(details_open, under, is_trailer);
    match action {
        Layer4EnterAction::SuspendLayer2(tab) => suspend_main_tab(ctx, ui, tab),
        Layer4EnterAction::KeepLayer2DataOnly(tab) => {
            let mut session = ctx.session.borrow_mut();
            session.layer2_residency = session.layer2_residency.downgrade_to_data_only(tab);
        }
    }
    let residency = ctx.session.borrow().layer2_residency;
    tracing::debug!(
        details_open,
        ?under,
        is_trailer,
        ?action,
        ?residency,
        "entered Layer 4 video player"
    );
    suspend_background_artwork(ctx, ui);
}

/// Called after Layer 4 (`Video-player`) exits and clears all player RAM + disk caches:
/// - Returns to Layer 3 (`Details`): re-hydrates Details artwork from ephemeral disk cache and
///   asynchronously warms Layer 2 (`N-1`) metadata (`DataOnly`) in the background.
/// - Returns to Layer 2 (`LiveGuide`): promotes warm `DataOnly` LiveGuide back to `Full` and
///   hydrates only visible channel logos (falling back to `page_cache` if needed).
pub(crate) fn on_layer4_exit(ctx: &BridgeContext, ui: &CloudStream) {
    match active_layer_of(false, !ui.get_details_title().is_empty(), ui.get_tab()) {
        ActiveLayer::Details { under } => {
            resume_active_screen_artwork(ctx, ui);
            preload_main_tab_async(ctx, under);
        }
        ActiveLayer::Main(tab) => {
            let residency = ctx.session.borrow().layer2_residency;
            execute_layer2_restore(ctx, ui, plan_layer3_exit(residency, tab));
        }
        ActiveLayer::Player { .. } => {}
    }
}

/// Marks a Layer 2 Main-page's cached disk snapshot stale (e.g. provider change, Refresh Home,
/// extension install/uninstall) and drops stale warm `N-1` RAM if that tab is behind an overlay.
pub(crate) fn invalidate_page(ctx: &BridgeContext, page: PageId) {
    ctx.services.page_cache.invalidate(page);
    ctx.session
        .borrow_mut()
        .tickets
        .cancel(RequestKind::PagePreload);
    let tab = page_to_tab(page);
    if let Some(ui) = ctx.window() {
        if !is_tab_foreground(&ui, tab) && ctx.session.borrow().layer2_residency.holds(tab) {
            drop_tab_ram_without_saving(ctx, &ui, tab);
        }
    }
}

fn execute_layer2_restore(ctx: &BridgeContext, ui: &CloudStream, action: Layer3ExitAction) {
    match action {
        Layer3ExitAction::ReuseWarmFull(tab) | Layer3ExitAction::HydrateDataOnly(tab) => {
            resume_warm_main_tab(ctx, ui, tab);
        }
        Layer3ExitAction::RestoreFromCache(tab) => restore_main_tab(ctx, ui, tab),
    }
}

fn page_to_tab(page: PageId) -> MainTab {
    match page {
        PageId::Home => MainTab::Home,
        PageId::Browse => MainTab::Browse,
        PageId::Search => MainTab::Search,
        PageId::Settings => MainTab::Settings,
    }
}

#[cfg(test)]
#[path = "layer_lifecycle_tests.rs"]
mod tests;
