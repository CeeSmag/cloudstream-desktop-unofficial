//! Restores a single entering Layer 2 Main-page from `page_cache` (or SQLite for Library),
//! applies data-only preloads, and resumes warm `N-1` tabs with viewport-only artwork hydration.

use page_cache::PageId;
use slint::{ComponentHandle, Model};

use crate::layer_stack::{Layer2Residency, MainTab};
use crate::pagination::pagination_model;
use crate::posters::{posters_from_browse, shelves_from_sections};
use crate::ui_events::PosterKind;
use crate::{BrowseFilter, CloudStream, HomeLayout, LiveGuide, SettingsView};

use super::bridge_context::BridgeContext;
use super::catalog_callbacks::load_browse_if_empty;
use super::catalog_events::{
    refresh_continue_watching_data, render_filtered_search_data, show_library,
};
use super::extension_catalog::{load_extensions_catalog, refresh_plugins};
use super::home_loading::load_home;
use super::home_preview::{render_current_slide, start_home_preview};
use super::layer_snapshots::{
    BrowsePageSnapshot, HomePageSnapshot, HomePreviewSnapshot, SearchPageSnapshot,
    SettingsPageSnapshot,
};
use super::live_guide::{populate_guide_data, show_channel, show_guide};
use super::plugin_list::show_new_catalog;
use super::poster_hydrate::hydrate_poster_images;
use super::repo_list::{show_repositories, show_saved_repositories, sync_open_repo_detail};
use super::settings_sections::lists_extensions;
use super::storage_usage_view::measure_storage_usage;
use super::surface_registry::reconcile_all_surfaces;

/// Restores `tab` synchronously from `page_cache` (or SQLite), marks it `Full` in RAM, and
/// hydrates only its visible viewport.
pub(crate) fn restore_main_tab(ctx: &BridgeContext, ui: &CloudStream, tab: MainTab) {
    match tab {
        MainTab::Home => restore_home(ctx, ui),
        MainTab::Browse => restore_browse(ctx, ui),
        MainTab::Search => restore_search(ctx, ui),
        MainTab::Library => show_library(ctx, ui),
        MainTab::Settings => restore_settings(ctx, ui),
    }
    ctx.session.borrow_mut().layer2_residency = Layer2Residency::Full(tab);
}

/// Resumes a Layer 2 tab that is already resident in RAM (`Full` or `DataOnly`) without reading
/// `page_cache`, refreshing SQLite-backed strips and hydrating only missing visible pixels.
pub(crate) fn resume_warm_main_tab(ctx: &BridgeContext, ui: &CloudStream, tab: MainTab) {
    ctx.session.borrow_mut().layer2_residency = Layer2Residency::Full(tab);
    match tab {
        MainTab::Home => resume_warm_home(ctx, ui),
        MainTab::Library => show_library(ctx, ui),
        MainTab::Settings => {
            measure_storage_usage(ctx);
            refresh_plugins(ctx, ui);
            reconcile_all_surfaces(ctx);
        }
        MainTab::Browse | MainTab::Search => reconcile_all_surfaces(ctx),
    }
}

fn resume_warm_home(ctx: &BridgeContext, ui: &CloudStream) {
    refresh_continue_watching_data(ctx, ui);
    if ui.get_home_layout() == HomeLayout::LiveGuide {
        show_channel(ctx, ui);
        reconcile_all_surfaces(ctx);
        return;
    }
    let needs_preview = {
        let session = ctx.session.borrow();
        session.home_preview.slides.is_empty() && !session.home_shelves.is_empty()
    };
    if needs_preview {
        let provider = ui.get_selected_provider().to_string();
        let shelves = ctx.session.borrow().home_shelves.clone();
        start_home_preview(ctx, ui, &provider, &shelves);
    }
    reconcile_all_surfaces(ctx);
}

/// Applies a Home snapshot's metadata/models into RAM without hydrating artwork (data-only).
pub(crate) fn apply_home_snapshot_data(
    ctx: &BridgeContext,
    ui: &CloudStream,
    snap: HomePageSnapshot,
) -> bool {
    let selected = ui.get_selected_provider().to_string();
    if snap.provider != selected || snap.shelves.is_empty() {
        return false;
    }
    let layout = if snap.is_live_guide {
        HomeLayout::LiveGuide
    } else {
        HomeLayout::Shelves
    };
    ui.set_home_layout(layout);
    ctx.session.borrow_mut().home_shelves = snap.shelves.clone();
    if snap.is_live_guide {
        restore_live_guide_state(ctx, ui, &snap);
        populate_guide_data(ctx, ui, &snap.provider);
        return true;
    }
    ui.set_home_shelves(shelves_from_sections(&snap.shelves));
    if !snap.preview.slides.is_empty() {
        restore_home_preview_data(ctx, snap.preview);
        render_current_slide(ctx, ui);
    }
    true
}

/// Applies a Browse snapshot's metadata/models into RAM without hydrating artwork (data-only).
pub(crate) fn apply_browse_snapshot_data(
    ctx: &BridgeContext,
    ui: &CloudStream,
    snap: BrowsePageSnapshot,
) -> bool {
    if snap.kind != ui.get_browse_kind().as_str() || snap.items.is_empty() {
        return false;
    }
    let items = snap.items;
    {
        let mut session = ctx.session.borrow_mut();
        session.browse_items = items.clone();
        session.browse_page = (snap.page, snap.total_pages);
    }
    ui.set_browse_message(snap.message.into());
    ui.set_browse_items(posters_from_browse(&items));
    let filter = ui.global::<BrowseFilter>();
    filter.set_current_page(i32::try_from(snap.page).unwrap_or(1));
    filter.set_total_pages(i32::try_from(snap.total_pages).unwrap_or(1));
    filter.set_pages(pagination_model(snap.page, snap.total_pages));
    true
}

/// Applies a Search snapshot's metadata/models into RAM without hydrating artwork (data-only).
pub(crate) fn apply_search_snapshot_data(
    ctx: &BridgeContext,
    ui: &CloudStream,
    snap: SearchPageSnapshot,
) -> bool {
    let Some(summary) = snap.summary else {
        return false;
    };
    ctx.session.borrow_mut().last_search = Some(summary.clone());
    render_filtered_search_data(ctx, ui, &summary);
    true
}

/// Applies a Settings snapshot's catalog/repository data into RAM without hydrating icons.
pub(crate) fn apply_settings_snapshot_data(
    ctx: &BridgeContext,
    ui: &CloudStream,
    snap: SettingsPageSnapshot,
) {
    {
        let mut session = ctx.session.borrow_mut();
        session.repositories = snap.repositories;
        session.available = snap.available;
        session.installed_times = snap.installed_times;
        session.not_video_hidden = snap.not_video_hidden;
    }
    show_repositories(ctx);
    show_new_catalog(ctx, ui);
    sync_open_repo_detail(ctx);
}

fn restore_home(ctx: &BridgeContext, ui: &CloudStream) {
    refresh_continue_watching_data(ctx, ui);
    let selected = ui.get_selected_provider().to_string();
    if let Some(snap) = ctx
        .services
        .page_cache
        .load::<HomePageSnapshot>(PageId::Home)
        .filter(|snap| snap.provider == selected && !snap.shelves.is_empty())
    {
        apply_home_snapshot(ctx, ui, snap);
        return;
    }
    if ui.get_home_shelves().row_count() > 0 {
        reconcile_all_surfaces(ctx);
        return;
    }
    hydrate_poster_images(ctx, PosterKind::Continue);
    if !selected.is_empty()
        && !ui.get_home_loading()
        && ctx.session.borrow().home_shelves.is_empty()
    {
        load_home(ctx);
    }
}

pub(crate) fn apply_home_snapshot(ctx: &BridgeContext, ui: &CloudStream, snap: HomePageSnapshot) {
    tracing::debug!(provider = %snap.provider, shelves = snap.shelves.len(), "restored Home from page_cache");
    let layout = if snap.is_live_guide {
        HomeLayout::LiveGuide
    } else {
        HomeLayout::Shelves
    };
    ui.set_home_layout(layout);
    ctx.session.borrow_mut().home_shelves = snap.shelves.clone();
    if snap.is_live_guide {
        restore_live_guide_state(ctx, ui, &snap);
        show_guide(ctx, ui, &snap.provider);
        return;
    }
    ui.set_home_shelves(shelves_from_sections(&snap.shelves));
    if !snap.preview.slides.is_empty() {
        restore_home_preview_data(ctx, snap.preview);
        render_current_slide(ctx, ui);
    } else {
        start_home_preview(ctx, ui, &snap.provider, &snap.shelves);
    }
    reconcile_all_surfaces(ctx);
}

fn restore_live_guide_state(ctx: &BridgeContext, ui: &CloudStream, snap: &HomePageSnapshot) {
    let mut session = ctx.session.borrow_mut();
    session.live_guide.provider = snap.live_guide_provider.clone();
    session.live_guide.focus.group = snap.live_guide_group;
    session.live_guide.search = snap.live_guide_search.clone();
    drop(session);
    ui.global::<LiveGuide>()
        .set_search_text(snap.live_guide_search.clone().into());
}

fn restore_home_preview_data(ctx: &BridgeContext, preview: HomePreviewSnapshot) {
    let mut session = ctx.session.borrow_mut();
    let state = &mut session.home_preview;
    state.provider = preview.provider;
    state.candidates = preview.candidates;
    state.next_candidate = preview.next_candidate;
    state.slides = preview.slides;
    state.current = preview.current;
    state.loading_more = false;
}

fn restore_browse(ctx: &BridgeContext, ui: &CloudStream) {
    if let Some(snap) = ctx
        .services
        .page_cache
        .load::<BrowsePageSnapshot>(PageId::Browse)
    {
        if apply_browse_snapshot_data(ctx, ui, snap) {
            tracing::debug!("restored Browse from page_cache");
            hydrate_poster_images(ctx, PosterKind::Browse);
            return;
        }
    }
    if ui.get_browse_items().row_count() > 0 {
        hydrate_poster_images(ctx, PosterKind::Browse);
    } else {
        load_browse_if_empty(ctx);
    }
}

fn restore_search(ctx: &BridgeContext, ui: &CloudStream) {
    if let Some(snap) = ctx
        .services
        .page_cache
        .load::<SearchPageSnapshot>(PageId::Search)
    {
        if apply_search_snapshot_data(ctx, ui, snap) {
            tracing::debug!("restored Search from page_cache");
            hydrate_poster_images(ctx, PosterKind::Search);
            return;
        }
    }
    if ui.get_search_items().row_count() > 0 {
        hydrate_poster_images(ctx, PosterKind::Search);
    }
}

fn restore_settings(ctx: &BridgeContext, ui: &CloudStream) {
    measure_storage_usage(ctx);
    if let Some(snap) = ctx
        .services
        .page_cache
        .load::<SettingsPageSnapshot>(PageId::Settings)
    {
        tracing::debug!(
            repos = snap.repositories.len(),
            plugins = snap.available.len(),
            "restored Settings from page_cache"
        );
        apply_settings_snapshot_data(ctx, ui, snap);
    } else if lists_extensions(ui.global::<SettingsView>().get_section()) {
        load_extensions_catalog(ctx);
    }
    show_saved_repositories(ctx);
    refresh_plugins(ctx, ui);
}
