//! Shows start-up progress, Home, search, Browse and title pages.

use std::time::Duration;

use crate::dub_groups::{dub_options, rows_of_group};
use crate::episode_groups::{chunk_for_resume, initial_season, season_episodes, season_labels};
use crate::focus_grid::FocusPoint;
use crate::home_scroll::reset_home_scroll;
use crate::layer_stack::MainTab;
use crate::pagination::pagination_model;
use crate::posters::{
    posters_from_bookmarks, posters_from_browse, posters_from_continue, posters_from_search,
    shelves_from_sections, string_model,
};
use crate::startup_progress::{home_loading_view, plugin_loading_view, StartupView};
use crate::ui_events::{DetailsPage, PosterKind};
use crate::{BrowseFilter, CloudStream, HomeActions, HomeLayout};
use app_services::BrowsePage;
use core_model::WatchProgress;
use slint::{ComponentHandle, Model, ModelRc};

use super::bridge_context::BridgeContext;
use super::details_artwork::show_details_artwork;
use super::details_lifecycle::cancel_details_artwork;
use super::details_page::{cast_items_model, format_details_meta};
use super::details_view::show_episode_list;
use super::details_viewport_hydration::sync_details_viewport;
use super::dub_picker::{remember_shown_group, show_dub_picker};
use super::extension_catalog::sync_home_providers;
use super::focus_screens::FocusScreen;
use super::home_expanded::close_expanded_shelf;
use super::home_loading::{load_home, HomeContent};
use super::home_preview::{clear_home_preview, start_home_preview};
use super::layer_lifecycle::{is_tab_foreground, mark_tab_resident_full};
use super::layer_suspend::{
    cache_browse_in_background, cache_home_in_background, cache_search_in_background,
};
use super::live_guide::{clear_guide, show_guide};
use super::poster_hydrate::{hydrate_poster_images, release_poster_images};
use super::repository_discovery::watch_discovered_repositories;
use super::session::DetailsTarget;
use super::title_extras_view::show_title_extras;
use super::title_search::{filtered_search_summary, search_message, SearchSummary};

/// Longest the start-up screen waits for Home after the plugins loaded; then Home shows its own
/// loading state.
const STARTUP_HOME_WAIT: Duration = Duration::from_secs(20);

pub(crate) fn show_startup_progress(
    ui: &CloudStream,
    finished: usize,
    total: usize,
    current: &str,
) {
    show_startup_view(ui, &plugin_loading_view(finished, total, current));
}

fn show_startup_view(ui: &CloudStream, view: &StartupView) {
    ui.set_startup_status(view.label.clone().into());
    ui.set_startup_progress(view.fraction);
    ui.set_startup_indeterminate(view.indeterminate);
}

pub(crate) fn show_startup_done(ctx: &BridgeContext, ui: &CloudStream, error: Option<String>) {
    let chosen = sync_home_providers(ctx, ui);
    match chosen {
        Some(first) => {
            show_startup_view(ui, &home_loading_view(&first));
            let weak = ctx.ui.clone();
            let cleanup = ctx.extras.borrow().cleanup.clone();
            slint::Timer::single_shot(STARTUP_HOME_WAIT, move || {
                if let Some(ui) = weak.upgrade() {
                    ui.set_starting(false);
                }
                if let Some(cleanup) = cleanup {
                    cleanup.notify_home_ready();
                }
            });
        }
        None => mark_home_arrived(ctx, ui),
    }
    if let Some(error) = error {
        ui.set_notice(error.into());
    }
    show_continue_watching(ctx, ui);
    load_home(ctx);
    watch_discovered_repositories(ctx);
}

/// Shows the bookmarked titles in the Library.
pub(crate) fn show_library(ctx: &BridgeContext, ui: &CloudStream) {
    match ctx.services.library.bookmarks() {
        Ok(bookmarks) => {
            ui.set_library_items(posters_from_bookmarks(&bookmarks));
            hydrate_poster_images(ctx, PosterKind::Library);
            if is_tab_foreground(ui, MainTab::Library) {
                mark_tab_resident_full(ctx, MainTab::Library);
            }
        }
        Err(error) => tracing::warn!(%error, "could not read the library"),
    }
}

/// Updates `continue_items` from `list` without replacing the Slint model when unchanged.
pub(crate) fn apply_continue_watching_data(ui: &CloudStream, list: &[WatchProgress]) {
    if continue_items_match(&ui.get_continue_items(), list) {
        return;
    }
    ui.set_continue_items(posters_from_continue(list));
}

/// Refreshes `continue_items` data from SQLite without triggering artwork hydration.
pub(crate) fn refresh_continue_watching_data(ctx: &BridgeContext, ui: &CloudStream) {
    let list = match ctx.services.library.continue_watching() {
        Ok(list) => list,
        Err(error) => {
            tracing::warn!(%error, "could not read the watch history");
            return;
        }
    };
    apply_continue_watching_data(ui, &list);
}

/// Shows the continue-watching row on Home and hydrates its visible posters.
pub(crate) fn show_continue_watching(ctx: &BridgeContext, ui: &CloudStream) {
    refresh_continue_watching_data(ctx, ui);
    hydrate_poster_images(ctx, PosterKind::Continue);
}

fn continue_items_match(existing: &ModelRc<crate::PosterItem>, list: &[WatchProgress]) -> bool {
    if existing.row_count() != list.len() {
        return false;
    }
    list.iter().enumerate().all(|(index, item)| {
        let Some(row) = existing.row_data(index) else {
            return false;
        };
        let expected_progress = item.fraction_watched().clamp(0.0, 1.0);
        let expected_poster = item.poster_url.as_deref().unwrap_or("");
        row.provider.as_str() == item.provider
            && row.url.as_str() == item.detail_url
            && row.media_key.as_str() == item.media_key
            && row.poster.as_str() == expected_poster
            && row.title.as_str() == item.title
            && (row.progress - expected_progress).abs() < 0.005
    })
}

/// Shows the provider's Home: the shelves, or the TV-style guide for a live-channel provider.
/// When Home is no longer the foreground tab, writes the snapshot straight to `page_cache`.
pub(crate) fn show_home(ctx: &BridgeContext, ui: &CloudStream, content: &HomeContent) {
    ui.set_home_loading(false);
    ui.global::<HomeActions>().set_refreshing(false);
    mark_home_arrived(ctx, ui);
    if !is_tab_foreground(ui, MainTab::Home) {
        cache_home_in_background(ctx, content);
        return;
    }
    close_expanded_shelf(ctx);
    // New shelves: an old position would point somewhere else in them.
    reset_home_scroll(ui);
    ctx.session.borrow_mut().home_shelves = content.shelves.clone();
    ui.set_home_layout(content.layout);
    tracing::debug!(provider = %content.provider, layout = ?content.layout, "home layout");
    if content.layout == HomeLayout::LiveGuide {
        clear_home_preview(ctx, ui);
        // The guide draws the channels itself; hidden shelves would only download their logos.
        ui.set_home_shelves(shelves_from_sections(&[]));
        release_poster_images(ctx, PosterKind::Shelf);
        show_guide(ctx, ui, &content.provider);
    } else {
        clear_guide(ctx, ui);
        ui.set_home_shelves(shelves_from_sections(&content.shelves));
        hydrate_poster_images(ctx, PosterKind::Shelf);
        start_home_preview(ctx, ui, &content.provider, &content.shelves);
    }
    mark_tab_resident_full(ctx, MainTab::Home);
}

fn mark_home_arrived(ctx: &BridgeContext, ui: &CloudStream) {
    ui.set_starting(false);
    if let Some(cleanup) = ctx.extras.borrow().cleanup.as_ref() {
        cleanup.notify_home_ready();
    }
    super::webview_dialog::on_home_arrived(ctx, ui);
    super::extension_catalog::check_plugin_updates_at_launch(ctx);
}

pub(crate) fn show_search(ctx: &BridgeContext, ui: &CloudStream, summary: &SearchSummary) {
    if !is_tab_foreground(ui, MainTab::Search) {
        ui.set_search_loading(false);
        cache_search_in_background(ctx, ui, summary.clone());
        return;
    }
    ctx.session.borrow_mut().last_search = Some(summary.clone());
    render_filtered_search(ctx, ui, summary);
    mark_tab_resident_full(ctx, MainTab::Search);
}

/// Re-applies the active Sub/Dub search filter to the last completed search, if any.
pub(crate) fn refresh_search_results(ctx: &BridgeContext, ui: &CloudStream) {
    let last = ctx.session.borrow().last_search.clone();
    if let Some(summary) = last {
        render_filtered_search(ctx, ui, &summary);
    }
}

/// Populates filtered Search items and message into Slint without hydrating poster images.
pub(crate) fn render_filtered_search_data(
    ctx: &BridgeContext,
    ui: &CloudStream,
    summary: &SearchSummary,
) {
    let active = ctx
        .services
        .settings
        .search_dub_filter()
        .unwrap_or_else(|error| {
            tracing::warn!(%error, "could not read search dub filter; showing all results");
            vec![
                core_model::DubStatus::None,
                core_model::DubStatus::Subbed,
                core_model::DubStatus::Dubbed,
            ]
        });
    let filtered = filtered_search_summary(summary, &active);
    ui.set_search_loading(false);
    ui.set_search_message(search_message(&filtered).into());
    ui.set_search_items(posters_from_search(&filtered.items));
}

fn render_filtered_search(ctx: &BridgeContext, ui: &CloudStream, summary: &SearchSummary) {
    render_filtered_search_data(ctx, ui, summary);
    hydrate_poster_images(ctx, PosterKind::Search);
}

pub(crate) fn show_browse(
    ctx: &BridgeContext,
    ui: &CloudStream,
    result: Result<BrowsePage, String>,
) {
    ui.set_browse_loading(false);
    let page = match result {
        Ok(page) => page,
        Err(error) => {
            ui.set_browse_message(format!("Browse could not load: {error}").into());
            return;
        }
    };
    if !is_tab_foreground(ui, MainTab::Browse) {
        cache_browse_in_background(ctx, ui, page);
        return;
    }
    let items = {
        let mut session = ctx.session.borrow_mut();
        session.browse_items = page.items;
        session.browse_page = (page.page, page.total_pages);
        session
            .focus
            .entry(FocusScreen::Browse)
            .or_default()
            .set(FocusPoint { row: 0, col: 0 });
        session.browse_items.clone()
    };
    if ui.get_tab() == 1 && ui.get_details_title().is_empty() {
        ui.set_focus_row(0);
        ui.set_focus_col(0);
    }
    let message = if items.is_empty() {
        "Nothing matches these filters."
    } else {
        ""
    };
    apply_browse_ui(ui, &items, (page.page, page.total_pages), message);
    hydrate_poster_images(ctx, PosterKind::Browse);
    mark_tab_resident_full(ctx, MainTab::Browse);
}

fn apply_browse_ui(
    ui: &CloudStream,
    items: &[app_services::BrowseItem],
    (page, total_pages): (u32, u32),
    message: &str,
) {
    ui.set_browse_message(message.into());
    ui.set_browse_items(posters_from_browse(items));
    let filter = ui.global::<BrowseFilter>();
    filter.set_current_page(i32::try_from(page).unwrap_or(1));
    filter.set_total_pages(i32::try_from(total_pages).unwrap_or(1));
    filter.set_pages(pagination_model(page, total_pages));
    filter.set_scroll_reset(filter.get_scroll_reset().wrapping_add(1));
}

/// Tags shown on a title page (providers can send dozens).
const MAX_TAGS: usize = 8;

pub(crate) fn show_details(ctx: &BridgeContext, ui: &CloudStream, page: DetailsPage) {
    cancel_details_artwork(ctx);
    let bookmarked = ctx
        .services
        .library
        .is_bookmarked(&page.provider, &page.url);
    let shown = match page.dub {
        Some(dub) => rows_of_group(&page.episodes, dub),
        None => page.episodes.clone(),
    };
    let season = initial_season(&shown, page.resume_target.as_ref());
    let resume_chunk = page.resume_target.as_ref().and_then(|target| {
        let sorted = season_episodes(&shown, season, true);
        chunk_for_resume(&sorted, target)
    });
    let meta_info = format_details_meta(&page);
    let cast_model = cast_items_model(&page.cast_members);
    let options = dub_options(&page.episodes);
    show_dub_picker(ui, &options, page.dub);
    ui.set_season_labels(string_model(season_labels(
        &shown,
        &page.extras.season_names,
    )));
    store_details_session(ctx, &page, shown, resume_chunk.unwrap_or(0));
    if let Some(dub) = page.dub.filter(|_| options.len() > 1) {
        remember_shown_group(ctx, &page.provider, &page.url, dub);
    }
    apply_details_page_ui(ui, page, bookmarked.unwrap_or(false), season);
    ui.set_details_meta_info(meta_info);
    ui.set_details_cast_items(cast_model);
    ctx.session.borrow_mut().viewports.details.reset();
    show_episode_list(ctx, ui);
    show_details_artwork(ctx, ui);
    show_title_extras(ctx, ui);
    sync_details_viewport(ctx, ui);
}

fn apply_details_page_ui(ui: &CloudStream, page: DetailsPage, bookmarked: bool, season: i32) {
    ui.set_details_loading(false);
    ui.set_details_bookmarked(bookmarked);
    ui.set_details_title(page.title.into());
    ui.set_details_plot(page.plot.into());
    ui.set_details_tags(string_model(page.tags.into_iter().take(MAX_TAGS)));
    ui.set_resume_label(page.resume.into());
    ui.set_season_filter(season);
    ui.set_details_resume_key(page.resume_media_key.unwrap_or_default().into());
}

fn store_details_session(
    ctx: &BridgeContext,
    page: &DetailsPage,
    shown: Vec<crate::ui_events::EpisodeRow>,
    episode_chunk: usize,
) {
    let mut session = ctx.session.borrow_mut();
    let poster_url = page
        .poster_url
        .clone()
        .or_else(|| session.details.poster_url.clone());
    session.details = DetailsTarget {
        provider: page.provider.clone(),
        url: page.url.clone(),
        data: page.data.clone(),
        media_key: page.media_key.clone(),
        poster_url,
        background_url: page.background_url.clone(),
        resume_media_key: page.resume_media_key.clone(),
        resume_target: page.resume_target.clone(),
        skip_ids: page.skip_ids.clone(),
        media_type: page.media_type.clone(),
        episodes_descending: false,
        episode_chunk,
        trailer_streams: Vec::new(),
        dub: page.dub,
        extras: page.extras.clone(),
    };
    session.episodes = shown;
    session.all_episodes.clone_from(&page.episodes);
}

#[cfg(test)]
#[path = "catalog_events_window_tests.rs"]
mod window_tests;
