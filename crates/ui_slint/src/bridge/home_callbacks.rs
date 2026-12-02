//! Tabs, notices, Home shelves, the hero and continue-watching.

use slint::{ComponentHandle, Model};

use crate::home_scroll::{is_home_on_screen, is_home_top_request, reset_home_scroll};
use crate::{CloudStream, HomeActions, SearchScope};

use super::bridge_context::BridgeContext;
use super::catalog_callbacks::load_browse_if_empty;
use super::catalog_events::show_library;
use super::details_callbacks::close_details_without_resume;
use super::details_loading::load_details;
use super::focus_navigation::restore_focus;
use super::home_expanded::close_expanded_shelf;
use super::home_loading::load_home;
use super::home_preview::clear_home_preview;
use super::plugin_settings_dialog::open_for as open_plugin_settings;
use super::storage_usage_view::measure_storage_usage;
use super::viewport_hydration::on_tab_changed;

/// The Home tab's index in the top bar.
const HOME_TAB: i32 = 0;
/// The Browse tab's index in the top bar.
const BROWSE_TAB: i32 = 1;
/// The Search tab's index in the top bar.
const SEARCH_TAB: i32 = 2;
/// The Library tab's index in the top bar.
const LIBRARY_TAB: i32 = 3;
const SETTINGS_TAB: i32 = 4;

pub(crate) fn wire_home(ctx: &BridgeContext, ui: &CloudStream) {
    let c = ctx.clone();
    ui.on_select_tab(move |tab| select_tab(&c, tab));
    let weak = ctx.ui.clone();
    ui.on_dismiss_notice(move || {
        if let Some(ui) = weak.upgrade() {
            ui.set_notice("".into());
        }
    });
    let c = ctx.clone();
    ui.on_open_shelf_item(move |shelf, index| open_shelf_item(&c, shelf, index));
    let c = ctx.clone();
    ui.on_open_library_hit(move |index| open_library_hit(&c, index));
    wire_home_actions(ctx, ui);
}

fn wire_home_actions(ctx: &BridgeContext, ui: &CloudStream) {
    let actions = ui.global::<HomeActions>();
    let c = ctx.clone();
    actions.on_refresh_home(move || refresh_home(&c));
    let c = ctx.clone();
    actions.on_open_settings(move || open_active_provider_settings(&c));
    let c = ctx.clone();
    actions.on_search_provider(move || search_active_provider(&c));
}

pub(crate) fn refresh_home(ctx: &BridgeContext) {
    let Some(ui) = ctx.window() else {
        return;
    };
    let provider = ui.get_selected_provider().to_string();
    if provider.is_empty() {
        return;
    }
    let from_tab = ui.get_tab();
    let was_details = !ui.get_details_title().is_empty();
    if was_details {
        close_details_without_resume(ctx);
    }
    if from_tab != HOME_TAB {
        ui.set_tab(HOME_TAB);
        on_tab_changed(ctx, &ui, from_tab, was_details);
    }
    tracing::debug!(provider = %provider, "ui home refresh requested");
    close_expanded_shelf(ctx);
    clear_home_preview(ctx, &ui);
    reset_home_scroll(&ui);
    load_home(ctx);
}

pub(crate) fn open_active_provider_settings(ctx: &BridgeContext) {
    let Some(ui) = ctx.window() else {
        return;
    };
    let provider = ui.get_selected_provider().to_string();
    if provider.is_empty() {
        return;
    }
    let Some(extension) = ctx.services.extensions.extension_for_provider(&provider) else {
        tracing::warn!(%provider, "active Home provider has no installed extension record");
        return;
    };
    tracing::debug!(%provider, file = %extension.file_name, "opening active provider settings");
    open_plugin_settings(ctx, extension.file_name);
}

pub(crate) fn search_active_provider(ctx: &BridgeContext) {
    let Some(ui) = ctx.window() else {
        return;
    };
    let provider = ui.get_selected_provider().to_string();
    if provider.is_empty() {
        return;
    }
    let from_tab = ui.get_tab();
    let was_details = !ui.get_details_title().is_empty();
    if was_details {
        close_details_without_resume(ctx);
    }
    ui.global::<SearchScope>().set_provider(provider.into());
    ui.set_tab(SEARCH_TAB);
    on_tab_changed(ctx, &ui, from_tab, was_details);
    ui.set_search_box_request(ui.get_search_box_request() + 1);
    restore_focus(ctx, &ui);
}

pub(crate) fn select_tab(ctx: &BridgeContext, tab: i32) {
    let Some(ui) = ctx.window() else {
        return;
    };
    let from_tab = ui.get_tab();
    let was_details = !ui.get_details_title().is_empty();
    let home_on_screen = is_home_on_screen(from_tab, was_details);
    tracing::debug!(from = from_tab, to = tab, home_on_screen, "ui tab selected");
    if was_details {
        close_details_without_resume(ctx);
    }
    if tab == SEARCH_TAB {
        // Navigating directly to the main Search tab searches across all enabled providers.
        ui.global::<SearchScope>().set_provider("".into());
    }
    ui.set_tab(tab);
    on_tab_changed(ctx, &ui, from_tab, was_details);
    if is_home_top_request(home_on_screen, tab) {
        // Coming back to Home from elsewhere keeps its place; Home pressed on Home starts over.
        close_expanded_shelf(ctx);
        reset_home_scroll(&ui);
    }
    if tab == BROWSE_TAB {
        load_browse_if_empty(ctx);
    }
    if tab == LIBRARY_TAB {
        show_library(ctx, &ui);
    }
    if tab == SETTINGS_TAB {
        measure_storage_usage(ctx);
    }
    restore_focus(ctx, &ui);
}

fn open_shelf_item(ctx: &BridgeContext, shelf: i32, index: i32) {
    let Some(ui) = ctx.window() else {
        return;
    };
    let item = ui
        .get_home_shelves()
        .row_data(row(shelf))
        .and_then(|section| section.items.row_data(row(index)));
    if let Some(item) = item {
        tracing::debug!(shelf, index, title = %item.title, provider = %item.provider, "opening home shelf item");
        load_details(ctx, &item);
    }
}

/// Opens a title of the continue-watching row (on Home) or of the Library.
fn open_library_hit(ctx: &BridgeContext, index: i32) {
    let Some(ui) = ctx.window() else {
        return;
    };
    let model = if ui.get_tab() == 0 {
        ui.get_continue_items()
    } else {
        ui.get_library_items()
    };
    if let Some(item) = model.row_data(row(index)) {
        load_details(ctx, &item);
    }
}

/// A Slint row index as a model index (negative indexes never match a row).
pub(crate) fn row(index: i32) -> usize {
    usize::try_from(index).unwrap_or(usize::MAX)
}
