//! Launch: which plugins load before Home and which after it.
//!
//! When Home's plugin is known from the last run (`app_services::KnownPlugins`), the last session's
//! Home shows at once (`home_refresh`) and the fresh one loads, starting only that plugin; the plugins that still have to run load beside it afterwards.
//! Otherwise every plugin that is not known loads first, with its progress on screen.

use std::time::{Duration, Instant};

use app_services::{home_providers, KnownPlugins, UiServices};
use page_cache::PageId;

use crate::background_work::{spawn_work, UiSender};
use crate::startup_progress::{home_loading_view, plugin_loading_view, StartupView};
use crate::ui_events::UiEvent;
use crate::CloudStream;

use super::bridge_context::BridgeContext;
use super::catalog_events::{mark_home_arrived, show_continue_watching};
use super::extension_catalog::{refresh_providers, sync_home_providers};
use super::home_loading::load_home;
use super::home_refresh::show_saved_home;
use super::layer_snapshots::HomePageSnapshot;
use super::repository_discovery::watch_discovered_repositories;

/// Longest the start-up screen waits for Home after its plugin is known; then Home shows its own
/// loading state and the remaining plugins load.
const STARTUP_HOME_WAIT: Duration = Duration::from_secs(20);

/// Registers the plugins known from the last run and loads the rest, off the UI thread.
pub(crate) fn start_extensions(ctx: &BridgeContext) {
    let services = ctx.owned_services();
    let sender = ctx.sender();
    spawn_work("load-extensions", move || {
        let known = match services.extensions.register_known() {
            Ok(known) => known,
            Err(error) => {
                sender.send(UiEvent::StartupDone {
                    error: Some(error.to_string()),
                });
                return;
            }
        };
        if is_home_known(&services, &known) {
            let saved = services.page_cache.load(PageId::Home).map(Box::new);
            sender.send(UiEvent::HomePluginKnown(Box::new(known), saved));
        } else {
            load_before_home(&services, &sender, known);
        }
    });
}

/// Whether the provider Home will show is settled before the other plugins load: the viewer's
/// choice is known, or no plugin left to load could offer a better first one.
fn is_home_known(services: &UiServices, known: &KnownPlugins) -> bool {
    let disabled = services.settings.disabled_providers().unwrap_or_default();
    let eligible = home_providers(&services.extensions.providers(), &disabled);
    let chosen = services.settings.home_provider().ok().flatten();
    let is_chosen_known =
        chosen.is_some_and(|name| eligible.iter().any(|provider| provider.name == name));
    is_chosen_known || (!eligible.is_empty() && !known.may_offer_more())
}

fn load_before_home(services: &UiServices, sender: &UiSender, known: KnownPlugins) {
    let report = services.extensions.load_pending(known, false, &|progress| {
        sender.send(UiEvent::StartupProgress {
            finished: progress.finished,
            total: progress.total,
            current: progress.current.clone(),
        });
    });
    sender.send(UiEvent::StartupDone {
        error: report.startup_notice(),
    });
}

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

/// Home's plugin is known: shows the last session's Home if there is one and loads the fresh one,
/// keeping `known` until that has arrived.
pub(crate) fn show_known_home(
    ctx: &BridgeContext,
    ui: &CloudStream,
    known: KnownPlugins,
    saved: Option<Box<HomePageSnapshot>>,
) {
    ctx.session.borrow_mut().pending_plugins = Some(known);
    begin_home(ctx, ui, saved);
}

/// Every plugin has loaded: loads Home and looks for repositories they added.
pub(crate) fn show_startup_done(ctx: &BridgeContext, ui: &CloudStream, error: Option<String>) {
    if let Some(error) = error {
        ui.set_app_notice(error.into());
    }
    begin_home(ctx, ui, None);
    watch_discovered_repositories(ctx);
}

fn begin_home(ctx: &BridgeContext, ui: &CloudStream, saved: Option<Box<HomePageSnapshot>>) {
    match sync_home_providers(ctx, ui) {
        Some(first) => {
            show_startup_view(ui, &home_loading_view(&first));
            stop_waiting_later(ctx);
        }
        None => mark_home_arrived(ctx, ui),
    }
    if let Some(saved) = saved {
        show_saved_home(ctx, ui, *saved);
    }
    show_continue_watching(ctx, ui);
    load_home(ctx);
}

/// Notes until when Home may take. Read by the UI tick rather than a timer of its own: a timer
/// still waiting when the app closes keeps every service alive past the shutdown.
fn stop_waiting_later(ctx: &BridgeContext) {
    ctx.session.borrow_mut().home_deadline = Some(Instant::now() + STARTUP_HOME_WAIT);
}

/// A slow Home may not hold the start-up screen, the cleanup or the other plugins forever.
pub(crate) fn stop_waiting_when_late(ctx: &BridgeContext, ui: &CloudStream, now: Instant) {
    let is_late = ctx
        .session
        .borrow_mut()
        .home_deadline
        .take_if(|deadline| now >= *deadline)
        .is_some();
    if !is_late {
        return;
    }
    ui.set_starting(false);
    if let Some(cleanup) = ctx.extras.borrow().cleanup.as_ref() {
        cleanup.notify_home_ready();
    }
    load_pending_plugins(ctx);
}

/// Loads the plugins that were left out so Home could come first; once per launch.
pub(crate) fn load_pending_plugins(ctx: &BridgeContext) {
    let Some(known) = ctx.session.borrow_mut().pending_plugins.take() else {
        return;
    };
    let services = ctx.owned_services();
    let sender = ctx.sender();
    spawn_work("load-pending-plugins", move || {
        let report = services.extensions.load_pending(known, true, &|_| {});
        services.extensions.remember_started_plugins();
        sender.send(UiEvent::PendingPluginsLoaded {
            error: report.startup_notice(),
        });
    });
}

/// The remaining plugins loaded: offers their providers and looks for repositories they added.
pub(crate) fn show_pending_plugins(ctx: &BridgeContext, ui: &CloudStream, error: Option<String>) {
    if let Some(error) = error {
        ui.set_app_notice(error.into());
    }
    refresh_providers(ctx, ui);
    watch_discovered_repositories(ctx);
}

#[cfg(test)]
#[path = "plugin_startup_window_tests.rs"]
mod window_tests;
