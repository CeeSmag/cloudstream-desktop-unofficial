//! Loads the Home shelves of the chosen provider in the background.

use app_services::{is_live_provider, select_home_provider, ServiceError, UiServices};
use core_model::{MainPageEntry, ProviderInfo, SearchResult};
use serde::{Deserialize, Serialize};
use slint::ComponentHandle;

use crate::background_work::spawn_work;
use crate::request_tickets::RequestKind;
use crate::ui_events::UiEvent;
use crate::{HomeActions, HomeLayout};

use super::bridge_context::BridgeContext;
use super::catalog_events::show_home;
use super::home_refresh::FailedRow;

/// One provider shelf shown on Home, together with the metadata needed to page it when expanded.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct HomeShelf {
    pub(crate) title: String,
    pub(crate) items: Vec<SearchResult>,
    pub(crate) provider: String,
    pub(crate) entry: MainPageEntry,
    pub(crate) section_index: usize,
    pub(crate) has_next: bool,
}

/// Everything Home shows for one provider: which layout, and its shelves.
#[derive(Debug, Clone)]
pub(crate) struct HomeContent {
    pub(crate) provider: String,
    pub(crate) layout: HomeLayout,
    pub(crate) shelves: Vec<HomeShelf>,
    /// The rows that could not be read, in the provider's order.
    pub(crate) failed: Vec<FailedRow>,
}

/// Loads every main-page shelf of the selected Home provider (or the first eligible one). The
/// layout switches at once (a live provider's guide shows its own loading state), the shelves
/// follow. When no provider declares a Home page (`has_main_page == true`), Home clears at once
/// without invoking `main_page`.
pub(crate) fn load_home(ctx: &BridgeContext) {
    let ticket = ctx.issue_ticket(RequestKind::Home);
    let services = ctx.owned_services();
    let sender = ctx.sender();
    let wanted = ctx
        .window()
        .map(|ui| ui.get_selected_provider().to_string())
        .unwrap_or_default();
    let Some(info) = chosen_provider(&services, &wanted) else {
        clear_home(ctx);
        return;
    };
    let layout = home_layout(&info);
    if let Some(ui) = ctx.window() {
        ui.set_home_loading(true);
        ui.global::<HomeActions>().set_refreshing(true);
        ui.set_home_layout(layout);
    }
    spawn_work("home", move || {
        // The plugin may have been offered from its last run: ask it what its Home is now.
        let info = services
            .extensions
            .running_provider(&info.name)
            .unwrap_or(info);
        let layout = home_layout(&info);
        let (shelves, failed) = provider_shelves(&services, &info);
        let content = HomeContent {
            provider: info.name,
            layout,
            shelves,
            failed,
        };
        sender.send(UiEvent::HomeLoaded(ticket, content));
    });
}

fn clear_home(ctx: &BridgeContext) {
    if let Some(ui) = ctx.window() {
        let empty = HomeContent {
            provider: String::new(),
            layout: HomeLayout::Shelves,
            shelves: Vec::new(),
            failed: Vec::new(),
        };
        show_home(ctx, &ui, &empty);
    }
}

/// The enabled `has_main_page == true` provider named `wanted`, or the first eligible one.
fn chosen_provider(services: &UiServices, wanted: &str) -> Option<ProviderInfo> {
    let disabled = services
        .settings
        .disabled_providers()
        .unwrap_or_else(|error| {
            tracing::warn!(%error, "could not read disabled providers; checking all Home providers");
            Vec::new()
        });
    let eligible = services.extensions.home_providers(&disabled);
    select_home_provider(&eligible, Some(wanted))
}

/// The TV-style guide for a provider of live channels only, else the shelves.
pub(crate) fn home_layout(info: &ProviderInfo) -> HomeLayout {
    if is_live_provider(&info.types) {
        HomeLayout::LiveGuide
    } else {
        HomeLayout::Shelves
    }
}

fn provider_shelves(
    services: &UiServices,
    info: &ProviderInfo,
) -> (Vec<HomeShelf>, Vec<FailedRow>) {
    let mut shelves = Vec::new();
    let mut failed = Vec::new();
    if !info.has_main_page {
        return (shelves, failed);
    }
    for entry in &info.main_page {
        match entry_shelves(services, info, entry) {
            Ok(mut read) => shelves.append(&mut read),
            Err(error) => {
                tracing::warn!(provider = %info.name, shelf = %entry.name, %error, "a Home shelf could not be loaded");
                failed.push(FailedRow {
                    entry: entry.name.clone(),
                    before: shelves.len(),
                });
            }
        }
    }
    (shelves, failed)
}

fn entry_shelves(
    services: &UiServices,
    info: &ProviderInfo,
    entry: &MainPageEntry,
) -> Result<Vec<HomeShelf>, ServiceError> {
    let Some(page) = services.catalog.home_for_provider(info, 1, entry)? else {
        return Ok(Vec::new());
    };
    let has_next = page.has_next;
    let shelves = page
        .items
        .into_iter()
        .enumerate()
        .map(|(section_index, section)| {
            let title = if section.name.is_empty() {
                entry.name.clone()
            } else {
                section.name
            };
            HomeShelf {
                title,
                items: section.list,
                provider: info.name.clone(),
                entry: entry.clone(),
                section_index,
                has_next,
            }
        });
    Ok(shelves.collect())
}

#[cfg(test)]
#[path = "home_providers_window_tests.rs"]
mod window_tests;
