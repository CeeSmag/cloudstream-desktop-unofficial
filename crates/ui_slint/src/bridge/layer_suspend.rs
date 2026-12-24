//! Suspends Layer 2 Main-pages from RAM into `page_cache` (or SQLite for Library) and caches
//! background responses that arrive after the user has already left a tab.

use app_services::BrowsePage;
use page_cache::PageId;
use slint::{ComponentHandle, ModelRc};

use crate::layer_stack::{Layer2Residency, MainTab};
use crate::{CloudStream, HomeLayout, RepoDetail, SearchScope, SettingsView};

use super::bridge_context::BridgeContext;
use super::extension_catalog::ExtensionsCatalog;
use super::home_expanded::close_expanded_shelf;
use super::home_loading::{HomeContent, HomeShelf};
use super::home_preview::clear_home_preview;
use super::layer_snapshots::{
    BrowsePageSnapshot, HomePageSnapshot, HomePreviewSnapshot, SearchPageSnapshot,
    SettingsPageSnapshot,
};
use super::live_guide::clear_guide_state;
use super::plugin_list::InstalledPlugins;
use super::surface_registry::hide_tab_surfaces;
use super::title_search::SearchSummary;

/// Suspends `tab` to `page_cache` (where applicable), clears all of its `Session` vectors and
/// Slint models from RAM, and lets go of its pictures (kept in the pool only as its budget allows).
pub(crate) fn suspend_main_tab(ctx: &BridgeContext, ui: &CloudStream, tab: MainTab) {
    match tab {
        MainTab::Home => suspend_home(ctx, ui),
        MainTab::Browse => suspend_browse(ctx, ui),
        MainTab::Search => suspend_search(ctx, ui),
        MainTab::Library => suspend_library(ctx, ui),
        MainTab::Settings => suspend_settings(ctx, ui),
    }
    hide_tab_surfaces(ctx, tab.index());
    let mut session = ctx.session.borrow_mut();
    if session.layer2_residency.holds(tab) {
        session.layer2_residency = Layer2Residency::Suspended;
    }
}

/// Drops `tab`'s RAM vectors, Slint models, and decoded pixels without overwriting `page_cache`
/// (used when a warm `N-1` tab is invalidated or superseded by a fresher background arrival).
pub(crate) fn drop_tab_ram_without_saving(ctx: &BridgeContext, ui: &CloudStream, tab: MainTab) {
    match tab {
        MainTab::Home => {
            close_expanded_shelf(ctx);
            clear_home_preview(ctx, ui);
            clear_guide_state(ctx, ui);
            ctx.session.borrow_mut().home_shelves = Vec::new();
            ui.set_home_shelves(ModelRc::default());
            ui.set_continue_items(ModelRc::default());
        }
        MainTab::Browse => {
            ctx.session.borrow_mut().browse_items = Vec::new();
            ui.set_browse_items(ModelRc::default());
        }
        MainTab::Search => {
            ctx.session.borrow_mut().last_search = None;
            ui.set_search_items(ModelRc::default());
        }
        MainTab::Library => suspend_library(ctx, ui),
        MainTab::Settings => {
            let mut session = ctx.session.borrow_mut();
            session.repositories = Vec::new();
            session.available = Vec::new();
            session.installed = InstalledPlugins::default();
            session.installed_times = std::collections::HashMap::new();
            drop(session);
            clear_settings_ui(ui);
        }
    }
    hide_tab_surfaces(ctx, tab.index());
    let mut session = ctx.session.borrow_mut();
    if session.layer2_residency.holds(tab) {
        session.layer2_residency = Layer2Residency::Suspended;
    }
}

fn clear_settings_ui(ui: &CloudStream) {
    ui.set_plugins(ModelRc::default());
    ui.set_repositories(ModelRc::default());
    ui.set_available_plugins(ModelRc::default());
    ui.global::<RepoDetail>().set_plugins(ModelRc::default());
    ui.global::<SettingsView>().set_query("".into());
}

fn drop_stale_warm_tab(ctx: &BridgeContext, tab: MainTab) {
    if !ctx.session.borrow().layer2_residency.holds(tab) {
        return;
    }
    if let Some(ui) = ctx.window() {
        drop_tab_ram_without_saving(ctx, &ui, tab);
    } else {
        ctx.session.borrow_mut().layer2_residency = Layer2Residency::Suspended;
    }
}

fn suspend_home(ctx: &BridgeContext, ui: &CloudStream) {
    let snapshot = capture_home_snapshot(ctx, ui);
    if let Some(snap) = snapshot {
        save_snapshot(ctx, PageId::Home, &snap);
        close_expanded_shelf(ctx);
        clear_home_preview(ctx, ui);
        clear_guide_state(ctx, ui);
        ctx.session.borrow_mut().home_shelves = Vec::new();
        ui.set_home_shelves(ModelRc::default());
        ui.set_continue_items(ModelRc::default());
        tracing::debug!(provider = %snap.provider, shelves = snap.shelves.len(), "suspended Home to page_cache");
    }
}

/// Saves the Home on screen for the next launch. Nothing is saved for an empty Home.
pub(crate) fn save_home(ctx: &BridgeContext, ui: &CloudStream) {
    if let Some(snap) = capture_home_snapshot(ctx, ui) {
        save_snapshot(ctx, PageId::Home, &snap);
    }
}

fn capture_home_snapshot(ctx: &BridgeContext, ui: &CloudStream) -> Option<HomePageSnapshot> {
    let session = ctx.session.borrow();
    if session.home_shelves.is_empty() && session.live_guide.groups.is_empty() {
        return None;
    }
    let preview = HomePreviewSnapshot {
        provider: session.home_preview.provider.clone(),
        candidates: session.home_preview.candidates.clone(),
        next_candidate: session.home_preview.next_candidate,
        slides: session.home_preview.slides.clone(),
        current: session.home_preview.current,
    };
    // The shelves' own provider: another one may be chosen while its Home still loads.
    let shown = session.home_shelves.first();
    Some(HomePageSnapshot {
        provider: shown.map_or_else(
            || ui.get_selected_provider().to_string(),
            |shelf| shelf.provider.clone(),
        ),
        is_live_guide: ui.get_home_layout() == HomeLayout::LiveGuide,
        shelves: session.home_shelves.clone(),
        preview,
        live_guide_provider: session.live_guide.provider.clone(),
        live_guide_group: session.live_guide.focus.group,
        live_guide_search: session.live_guide.search.clone(),
    })
}

fn suspend_browse(ctx: &BridgeContext, ui: &CloudStream) {
    let snapshot = {
        let mut session = ctx.session.borrow_mut();
        if session.browse_items.is_empty() {
            None
        } else {
            let items = std::mem::take(&mut session.browse_items);
            let (page, total_pages) = session.browse_page;
            Some(BrowsePageSnapshot {
                kind: ui.get_browse_kind().to_string(),
                items,
                page,
                total_pages,
                message: ui.get_browse_message().to_string(),
            })
        }
    };
    if let Some(snap) = snapshot {
        save_snapshot(ctx, PageId::Browse, &snap);
        ui.set_browse_items(ModelRc::default());
        tracing::debug!(items = snap.items.len(), "suspended Browse to page_cache");
    }
}

fn suspend_search(ctx: &BridgeContext, ui: &CloudStream) {
    let summary = ctx.session.borrow_mut().last_search.take();
    if let Some(summary) = summary {
        let snap = SearchPageSnapshot {
            query: ui.get_search_query().to_string(),
            scope_provider: ui.global::<SearchScope>().get_provider().to_string(),
            summary: Some(summary),
            message: ui.get_search_message().to_string(),
        };
        save_snapshot(ctx, PageId::Search, &snap);
        ui.set_search_items(ModelRc::default());
        tracing::debug!("suspended Search to page_cache");
    }
}

fn suspend_library(_ctx: &BridgeContext, ui: &CloudStream) {
    // Library is authoritatively persisted in SQLite (`BookmarkStore`); drop only its RAM model.
    ui.set_library_items(ModelRc::default());
}

fn suspend_settings(ctx: &BridgeContext, ui: &CloudStream) {
    let snapshot = {
        let mut session = ctx.session.borrow_mut();
        if session.repositories.is_empty() && session.available.is_empty() {
            None
        } else {
            Some(SettingsPageSnapshot {
                repositories: std::mem::take(&mut session.repositories),
                available: std::mem::take(&mut session.available),
                installed_times: std::mem::take(&mut session.installed_times),
                not_video_hidden: session.not_video_hidden,
            })
        }
    };
    if let Some(snap) = snapshot {
        save_snapshot(ctx, PageId::Settings, &snap);
        tracing::debug!(
            repos = snap.repositories.len(),
            plugins = snap.available.len(),
            "suspended Settings to page_cache"
        );
    }
    ctx.session.borrow_mut().installed = InstalledPlugins::default();
    clear_settings_ui(ui);
}

/// Caches a `HomeLoaded` reply directly to `page_cache` when Home is no longer foreground.
pub(crate) fn cache_home_in_background(
    ctx: &BridgeContext,
    content: &HomeContent,
    shelves: Vec<HomeShelf>,
) {
    let snap = HomePageSnapshot {
        provider: content.provider.clone(),
        is_live_guide: content.layout == HomeLayout::LiveGuide,
        shelves,
        preview: HomePreviewSnapshot::default(),
        live_guide_provider: String::new(),
        live_guide_group: 0,
        live_guide_search: String::new(),
    };
    save_snapshot(ctx, PageId::Home, &snap);
    drop_stale_warm_tab(ctx, MainTab::Home);
    tracing::debug!(provider = %content.provider, "cached background HomeLoaded without holding RAM");
}

/// Caches a `BrowseLoaded` reply directly to `page_cache` when Browse is no longer foreground.
pub(crate) fn cache_browse_in_background(ctx: &BridgeContext, ui: &CloudStream, page: BrowsePage) {
    let message = if page.items.is_empty() {
        "Nothing matches these filters.".to_owned()
    } else {
        String::new()
    };
    let snap = BrowsePageSnapshot {
        kind: ui.get_browse_kind().to_string(),
        items: page.items,
        page: page.page,
        total_pages: page.total_pages,
        message,
    };
    save_snapshot(ctx, PageId::Browse, &snap);
    drop_stale_warm_tab(ctx, MainTab::Browse);
    tracing::debug!(
        page = snap.page,
        "cached background BrowseLoaded without holding RAM"
    );
}

/// Caches a `SearchLoaded` reply directly to `page_cache` when Search is no longer foreground.
pub(crate) fn cache_search_in_background(
    ctx: &BridgeContext,
    ui: &CloudStream,
    summary: SearchSummary,
) {
    let snap = SearchPageSnapshot {
        query: summary.query.clone(),
        scope_provider: ui.global::<SearchScope>().get_provider().to_string(),
        summary: Some(summary),
        message: String::new(),
    };
    save_snapshot(ctx, PageId::Search, &snap);
    drop_stale_warm_tab(ctx, MainTab::Search);
    tracing::debug!("cached background SearchLoaded without holding RAM");
}

/// Caches an `ExtensionsLoaded` reply directly to `page_cache` when Settings is not foreground.
pub(crate) fn cache_settings_in_background(ctx: &BridgeContext, catalog: ExtensionsCatalog) {
    let snap = SettingsPageSnapshot {
        repositories: catalog.repositories,
        available: catalog.plugins,
        installed_times: catalog.installed_times,
        not_video_hidden: catalog.not_video,
    };
    save_snapshot(ctx, PageId::Settings, &snap);
    drop_stale_warm_tab(ctx, MainTab::Settings);
    tracing::debug!(
        repos = snap.repositories.len(),
        plugins = snap.available.len(),
        "cached background ExtensionsLoaded without holding RAM"
    );
}

fn save_snapshot<T: serde::Serialize>(ctx: &BridgeContext, page: PageId, snapshot: &T) {
    if let Err(error) = ctx.services.page_cache.save(page, snapshot) {
        tracing::warn!(?page, %error, "could not suspend page snapshot to disk");
    }
}
