//! Loads the Home shelves of the chosen provider in the background.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use app_services::{is_live_provider, select_home_provider, HomeRowAnswer, UiServices};
use core_model::{MainPageEntry, ProviderInfo, SearchResult};
use serde::{Deserialize, Serialize};
use slint::ComponentHandle;

use crate::background_work::{spawn_work, UiSender};
use crate::request_tickets::{RequestKind, Ticket};
use crate::ui_events::UiEvent;
use crate::{HomeActions, HomeLayout};

use super::arrived_rows::ArrivedRows;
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
    let job = {
        let mut session = ctx.session.borrow_mut();
        // The rows of the load this one replaces would only keep its plugin busy.
        session.home_stop.store(true, Ordering::SeqCst);
        session.home_stop = Arc::default();
        HomeJob {
            ticket,
            // The saved Home stays until every row is here; otherwise rows show as they come.
            in_pieces: session.unfinished_home.is_none(),
            stop: Arc::clone(&session.home_stop),
        }
    };
    spawn_work("home", move || {
        // The plugin may have been offered from its last run: ask it what its Home is now.
        let info = services
            .extensions
            .running_provider(&info.name)
            .unwrap_or(info);
        let content = read_home(&services, &info, &job, &sender);
        sender.send(UiEvent::HomeLoaded(job.ticket, content));
    });
}

/// One Home load.
struct HomeJob {
    ticket: Ticket,
    in_pieces: bool,
    stop: Arc<AtomicBool>,
}

/// Reads every row of `info`'s Home, sending rows ahead as they arrive when the job wants that.
fn read_home(
    services: &UiServices,
    info: &ProviderInfo,
    job: &HomeJob,
    sender: &UiSender,
) -> HomeContent {
    let layout = home_layout(info);
    let content = |shelves, failed| HomeContent {
        provider: info.name.clone(),
        layout,
        shelves,
        failed,
    };
    // The guide is built from all rows at once.
    let in_pieces = job.in_pieces && layout == HomeLayout::Shelves;
    let names = info.main_page.iter().map(|entry| entry.name.clone());
    let rows = Mutex::new(ArrivedRows::new(names.collect()));
    services
        .catalog
        .home_rows(info, &job.stop, &|index, answer| {
            let shelves = row_shelves(info, index, answer);
            // Sent under the lock, so pieces leave in order (a channel send does not wait).
            let mut rows = rows.lock().unwrap_or_else(PoisonError::into_inner);
            let ready = rows.add(index, shelves);
            if in_pieces && !ready.is_empty() {
                let piece = content(ready, Vec::new());
                sender.send(UiEvent::HomeRowsArrived(job.ticket, piece));
            }
        });
    let rows = rows.into_inner().unwrap_or_else(PoisonError::into_inner);
    let (shelves, failed) = rows.finish();
    content(shelves, failed)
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

/// The shelves of row `index`; `None` when it could not be read.
fn row_shelves(info: &ProviderInfo, index: usize, answer: HomeRowAnswer) -> Option<Vec<HomeShelf>> {
    let entry = info.main_page.get(index)?;
    let page = match answer {
        Ok(page) => page.unwrap_or_default(),
        Err(error) => {
            tracing::warn!(provider = %info.name, shelf = %entry.name, %error, "a Home shelf could not be loaded");
            return None;
        }
    };
    let has_next = page.has_next;
    let sections = page.items.into_iter().enumerate();
    let shelves = sections.map(|(section_index, section)| HomeShelf {
        title: if section.name.is_empty() {
            entry.name.clone()
        } else {
            section.name
        },
        items: section.list,
        provider: info.name.clone(),
        entry: entry.clone(),
        section_index,
        has_next,
    });
    Some(shelves.collect())
}

#[cfg(test)]
#[path = "home_providers_window_tests.rs"]
mod window_tests;
