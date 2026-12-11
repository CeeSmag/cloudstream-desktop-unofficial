//! Suspends all background UI artwork while fullscreen video plays and restores only the active
//! screen's visible artwork from disk cache when playback ends.

use slint::{ComponentHandle, Image, Model, ModelRc};

use crate::ui_events::{IconList, PosterKind};
use crate::{
    CloudStream, HomeExpanded, HomeLayout, HomePreview, LiveGuide, PosterItem, RepoDetail,
    TitlePageExtras,
};

use super::bridge_context::BridgeContext;
use super::details_artwork::show_details_artwork;
use super::details_lifecycle::cancel_details_artwork;
use super::details_viewport_hydration::sync_details_viewport;
use super::home_preview::cancel_home_preview_artwork;
use super::icon_hydrate::hydrate_icons;
use super::poster_hydrate::hydrate_poster_images;
use super::title_extras_view::rehydrate_title_extras_logo;
use super::viewport_hydration::sync_home_hero_visibility;

/// The UI screen behind the video player that should be re-hydrated when playback closes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ActiveScreen {
    Details,
    HomeLive,
    HomeShelves,
    Browse,
    Search,
    Library,
    Settings,
}

/// Determines which screen owns visible artwork from window state.
pub(crate) fn active_screen_of(details_open: bool, tab: i32, live_home: bool) -> ActiveScreen {
    if details_open {
        return ActiveScreen::Details;
    }
    match tab {
        0 if live_home => ActiveScreen::HomeLive,
        0 => ActiveScreen::HomeShelves,
        1 => ActiveScreen::Browse,
        2 => ActiveScreen::Search,
        3 => ActiveScreen::Library,
        _ => ActiveScreen::Settings,
    }
}

/// Drops every decoded background image from Slint models, `ImageStore`, and `ArtworkLoader` RAM
/// when fullscreen playback starts. Disk files stay intact for instant return.
pub(crate) fn suspend_background_artwork(ctx: &BridgeContext, ui: &CloudStream) {
    clear_poster_models(ui);
    clear_details_and_preview_images(ui);
    clear_extension_icons(ui);
    ctx.picture_batch.clear();
    ctx.images.with(|store| {
        store.release_all_holders();
        store.evict_pool();
    });
    ctx.session.borrow_mut().viewports.reset_bounds();
    let cancelled = cancel_details_artwork(ctx) + ctx.services.artwork.cancel_pending();
    cancel_home_preview_artwork(ctx);
    ctx.services.artwork.clear_memory();
    tracing::debug!(cancelled, "suspended background UI artwork for playback");
}

/// Re-hydrates artwork only for the screen currently visible behind the closing player.
pub(crate) fn resume_active_screen_artwork(ctx: &BridgeContext, ui: &CloudStream) {
    let screen = active_screen_of(
        !ui.get_details_title().is_empty(),
        ui.get_tab(),
        ui.get_home_layout() == HomeLayout::LiveGuide,
    );
    tracing::debug!(?screen, "resuming active screen artwork after playback");
    match screen {
        ActiveScreen::Details => resume_details(ctx, ui),
        ActiveScreen::HomeLive => hydrate_poster_images(ctx, PosterKind::Channel),
        ActiveScreen::HomeShelves => resume_home(ctx, ui),
        ActiveScreen::Browse => hydrate_poster_images(ctx, PosterKind::Browse),
        ActiveScreen::Search => hydrate_poster_images(ctx, PosterKind::Search),
        ActiveScreen::Library => hydrate_poster_images(ctx, PosterKind::Library),
        ActiveScreen::Settings => resume_extensions(ctx, ui),
    }
}

fn resume_details(ctx: &BridgeContext, ui: &CloudStream) {
    show_details_artwork(ctx, ui);
    rehydrate_title_extras_logo(ctx);
    sync_details_viewport(ctx, ui);
}

fn resume_home(ctx: &BridgeContext, ui: &CloudStream) {
    // Enqueue lowest-to-highest visual priority so ArtworkLoader's LIFO stack pops
    // Hero backdrop/logo -> Continue watching -> top shelves (left-to-right) first.
    if ui.global::<HomeExpanded>().get_shelf_index() >= 0 {
        hydrate_poster_images(ctx, PosterKind::HomeExpanded);
    }
    hydrate_poster_images(ctx, PosterKind::Shelf);
    hydrate_poster_images(ctx, PosterKind::Continue);
    sync_home_hero_visibility(ctx, ui);
}

pub(crate) fn resume_extensions(ctx: &BridgeContext, ui: &CloudStream) {
    if ui.get_settings_page_index() != 2 {
        return;
    }
    if ui.get_extensions_tab() == 1 {
        hydrate_icons(ctx, IconList::Installed);
        hydrate_icons(ctx, IconList::Catalog);
    } else if !ui.global::<RepoDetail>().get_open_url().is_empty() {
        hydrate_icons(ctx, IconList::RepositoryDetail);
    } else {
        hydrate_icons(ctx, IconList::Repositories);
    }
}

fn clear_poster_models(ui: &CloudStream) {
    clear_poster_model(&ui.get_continue_items());
    clear_poster_model(&ui.get_search_items());
    clear_poster_model(&ui.get_browse_items());
    clear_poster_model(&ui.get_library_items());
    clear_poster_model(&ui.global::<HomeExpanded>().get_items());
    clear_poster_model(&ui.global::<LiveGuide>().get_channels());
    for shelf in ui.get_home_shelves().iter() {
        clear_poster_model(&shelf.items);
    }
}

pub(crate) fn clear_poster_model(model: &ModelRc<PosterItem>) {
    for index in 0..model.row_count() {
        if let Some(mut item) = model.row_data(index) {
            if item.image.size().width > 0 {
                item.image = Image::default();
                model.set_row_data(index, item);
            }
        }
    }
}

fn clear_details_and_preview_images(ui: &CloudStream) {
    let preview = ui.global::<HomePreview>();
    preview.set_backdrop(Image::default());
    preview.set_logo(Image::default());
    ui.set_details_poster(Image::default());
    ui.set_details_backdrop(Image::default());
    let extras = ui.global::<TitlePageExtras>();
    extras.set_logo(Image::default());
    clear_poster_model(&extras.get_recommendations());
    clear_episode_images(ui);
    clear_cast_images(ui);
}

fn clear_episode_images(ui: &CloudStream) {
    let model = ui.get_episodes();
    for index in 0..model.row_count() {
        if let Some(mut row) = model.row_data(index) {
            if row.image.size().width > 0 {
                row.image = Image::default();
                model.set_row_data(index, row);
            }
        }
    }
}

fn clear_cast_images(ui: &CloudStream) {
    let model = ui.get_details_cast_items();
    for index in 0..model.row_count() {
        if let Some(mut row) = model.row_data(index) {
            if row.image.size().width > 0 {
                row.image = Image::default();
                model.set_row_data(index, row);
            }
        }
    }
}

fn clear_extension_icons(ui: &CloudStream) {
    clear_repo_icons(&ui.get_repositories());
    clear_available_icons(&ui.get_available_plugins());
    clear_plugin_icons(&ui.get_plugins());
    let detail = ui.global::<RepoDetail>();
    clear_available_icons(&detail.get_plugins());
    detail.set_icon(Image::default());
    detail.set_has_icon(false);
}

pub(crate) fn clear_repo_icons(model: &ModelRc<crate::RepositoryItem>) {
    for index in 0..model.row_count() {
        if let Some(mut row) = model.row_data(index) {
            if row.has_icon {
                row.icon = Image::default();
                row.has_icon = false;
                model.set_row_data(index, row);
            }
        }
    }
}

pub(crate) fn clear_available_icons(model: &ModelRc<crate::AvailablePlugin>) {
    for index in 0..model.row_count() {
        if let Some(mut row) = model.row_data(index) {
            if row.has_icon {
                row.icon = Image::default();
                row.has_icon = false;
                model.set_row_data(index, row);
            }
        }
    }
}

pub(crate) fn clear_plugin_icons(model: &ModelRc<crate::PluginItem>) {
    for index in 0..model.row_count() {
        if let Some(mut row) = model.row_data(index) {
            if row.has_icon {
                row.icon = Image::default();
                row.has_icon = false;
                model.set_row_data(index, row);
            }
        }
    }
}

#[cfg(test)]
#[path = "artwork_suspend_tests.rs"]
mod tests;
