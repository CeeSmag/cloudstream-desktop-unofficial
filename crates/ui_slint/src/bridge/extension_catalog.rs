//! The catalog behind Settings > Plugins and Repositories: repositories, the plugins they offer, the installed plugins.

use std::collections::HashMap;
use std::time::Instant;

use app_services::{home_providers, select_home_provider, PluginHit};
use slint::{ComponentHandle, ModelRc, VecModel};

use crate::background_work::spawn_work;
use crate::icon_address::icon_address;
use crate::language_flag::language_display;
use crate::layer_stack::MainTab;
use crate::plugin_filter::format_file_size;
use crate::plugin_rows::{plugin_rows_with_extras, PluginRowExtras};
use crate::posters::string_model;
use crate::request_tickets::RequestKind;
use crate::text_sanitize::clean_display_text;
use crate::ui_events::UiEvent;
use crate::{AvailablePlugin, CloudStream, HomeActions, PluginUpdates};

use super::bridge_context::BridgeContext;
use super::catalog_events::show_continue_watching;
use super::layer_lifecycle::{is_tab_foreground, mark_tab_resident_full};
use super::layer_suspend::cache_settings_in_background;
use super::plugin_list::{show_installed, show_new_catalog, InstalledPlugins};
use super::repo_list::{show_repositories, show_saved_repositories, sync_open_repo_detail};

/// Why the catalog is read.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CatalogLoad {
    /// Settings > Plugins or Repositories needs it (opened, or after a change): problems are shown.
    #[default]
    Page,
    /// The plugin-update check after Home appears (`docs/PLUGIN_UPDATES.md`): quiet, because
    /// being offline at launch is not worth a pop-up.
    Launch,
}

/// What Settings > Plugins and Repositories list.
#[derive(Debug, Default)]
pub(crate) struct ExtensionsCatalog {
    pub(crate) reason: CatalogLoad,
    /// How long reading every repository took.
    pub(crate) elapsed_ms: u128,
    pub(crate) repositories: Vec<core_model::RepositoryEntry>,
    pub(crate) plugins: Vec<PluginHit>,
    pub(crate) installed_times: HashMap<String, i64>,
    /// How many listings were left out because they are not video plugins.
    pub(crate) not_video: usize,
    pub(crate) error: Option<String>,
}

/// Loads the repositories and the plugins they offer (downloads every repository once).
pub(crate) fn load_extensions_catalog(ctx: &BridgeContext) {
    load_catalog(ctx, CatalogLoad::Page);
}

/// Once per launch, after Home is on screen: reads the catalog so installed plugins with a newer
/// version show in the top bar (`docs/PLUGIN_UPDATES.md`). It also warms the index
/// Settings uses.
pub(crate) fn check_plugin_updates_at_launch(ctx: &BridgeContext) {
    {
        let mut session = ctx.session.borrow_mut();
        if session.plugin_check_started {
            return;
        }
        session.plugin_check_started = true;
    }
    tracing::debug!("plugin update check started");
    load_catalog(ctx, CatalogLoad::Launch);
}

fn load_catalog(ctx: &BridgeContext, reason: CatalogLoad) {
    if let Some(ui) = ctx.window() {
        ui.set_plugins_loading(true);
    }
    if reason == CatalogLoad::Page {
        show_saved_repositories(ctx);
    }
    let services = ctx.owned_services();
    let sender = ctx.sender();
    // A list may be read again while an earlier look at it is still on its way here.
    let ticket = ctx.issue_ticket(RequestKind::ExtensionsCatalog);
    spawn_work("extensions-catalog", move || {
        let started = Instant::now();
        let mut catalog = ExtensionsCatalog {
            reason,
            ..ExtensionsCatalog::default()
        };
        match services.repositories.list() {
            Ok(list) => catalog.repositories = list,
            Err(error) => catalog.error = Some(error.to_string()),
        }
        match services.repositories.all_plugins() {
            Ok(hits) => catalog.plugins = hits,
            Err(error) => catalog.error = Some(error.to_string()),
        }
        if let Ok(refused) = services.repositories.refused_plugins() {
            catalog.not_video = refused.len();
            // Installed before content types were recorded: the listings settle them now.
            let every: Vec<PluginHit> = catalog.plugins.iter().cloned().chain(refused).collect();
            services.extensions.backfill_declared_types(&every);
        }
        // Installed before icons were kept: the listings fill them in.
        let offered: Vec<_> = catalog
            .plugins
            .iter()
            .map(|hit| hit.plugin.clone())
            .collect();
        services.extensions.remember_icons(&offered);
        catalog.installed_times = installed_times(&services);
        catalog.elapsed_ms = started.elapsed().as_millis();
        sender.send(UiEvent::ExtensionsLoaded(ticket, Box::new(catalog)));
    });
}

/// Installed plugins' internal names mapped to when they were installed (0 when unknown).
fn installed_times(services: &app_services::UiServices) -> HashMap<String, i64> {
    services
        .extensions
        .installed()
        .map(|list| {
            list.into_iter()
                .map(|ext| (ext.internal_name, ext.installed_at_ms))
                .collect()
        })
        .unwrap_or_default()
}

/// Shows the catalog in Settings (Repositories, the opened one, and Plugins).
/// When Settings is not foreground (such as the launch update check), updates only the top-bar
/// badge/providers and writes the catalog straight to `page_cache` without allocating RAM models.
pub(crate) fn show_catalog(ctx: &BridgeContext, ui: &CloudStream, catalog: ExtensionsCatalog) {
    ui.set_plugins_loading(false);
    if let Some(error) = &catalog.error {
        tracing::warn!(%error, reason = ?catalog.reason, "the plugin catalog is incomplete");
        if catalog.reason == CatalogLoad::Page {
            ui.set_app_notice(format!("Some repositories could not be read: {error}").into());
        }
    }
    let (reason, elapsed_ms) = (catalog.reason, catalog.elapsed_ms);
    if !is_tab_foreground(ui, MainTab::Settings) {
        let outdated = update_outdated_badge(ctx, ui, &catalog.plugins);
        cache_settings_in_background(ctx, catalog);
        refresh_providers(ctx, ui);
        if reason == CatalogLoad::Launch {
            tracing::info!(outdated, elapsed_ms, "plugin update check done");
        }
        return;
    }
    {
        let mut session = ctx.session.borrow_mut();
        session.repositories = catalog.repositories;
        session.available = catalog.plugins;
        session.installed_times = catalog.installed_times;
        session.not_video_hidden = catalog.not_video;
    }
    show_repositories(ctx);
    show_new_catalog(ctx, ui);
    sync_open_repo_detail(ctx);
    // Reading the catalog can settle the support of plugins installed before it was recorded.
    let outdated = refresh_plugins(ctx, ui);
    refresh_providers(ctx, ui);
    mark_tab_resident_full(ctx, MainTab::Settings);
    if reason == CatalogLoad::Launch {
        tracing::info!(outdated, elapsed_ms, "plugin update check done");
    }
}

fn update_outdated_badge(ctx: &BridgeContext, ui: &CloudStream, available: &[PluginHit]) -> usize {
    let Ok(list) = ctx.services.extensions.installed_with_status() else {
        return 0;
    };
    let languages = catalog_languages(available);
    let shown = plugin_rows_with_extras(&list, &languages, available, &PluginRowExtras::default());
    ui.global::<PluginUpdates>()
        .set_count(i32::try_from(shown.outdated).unwrap_or(i32::MAX));
    shown.outdated
}

pub(crate) fn available_row(
    hit: &PluginHit,
    installed: &HashMap<String, i64>,
    show_repository: bool,
) -> AvailablePlugin {
    let plugin = &hit.plugin;
    let mut parts = vec![format!("v{}", plugin.version)];
    if show_repository && !hit.repository_name.is_empty() {
        parts.push(hit.repository_name.clone());
    }
    if let Some(language) = plugin
        .language
        .as_deref()
        .filter(|language| !language.is_empty())
    {
        parts.push(language_display(language));
    }
    if let Some(size) = format_file_size(plugin.file_size) {
        parts.push(size);
    }
    AvailablePlugin {
        key: plugin_key(hit).into(),
        name: clean_display_text(&plugin.name).into(),
        detail: parts.join(" · ").into(),
        description: plugin
            .description
            .as_deref()
            .map(clean_display_text)
            .unwrap_or_default()
            .into(),
        installed: installed.contains_key(&plugin.internal_name),
        icon_url: icon_address(plugin.icon_url.as_deref())
            .unwrap_or_default()
            .into(),
        ..AvailablePlugin::default()
    }
}

/// Names a plugin by its repository and internal name.
pub(crate) fn plugin_key(hit: &PluginHit) -> String {
    format!("{}\n{}", hit.repository_url, hit.plugin.internal_name)
}

/// Shows the installed plugins in Settings, and in the top bar how many can be updated (also
/// returned).
pub(crate) fn refresh_plugins(ctx: &BridgeContext, ui: &CloudStream) -> usize {
    match ctx.services.extensions.installed_with_status() {
        Ok(list) => {
            let rollbacks = ctx.services.extensions.rollback_versions();
            let without_settings = ctx.services.extensions.plugins_without_settings();
            let rows = {
                let session = ctx.session.borrow();
                let languages = catalog_languages(&session.available);
                let extras = PluginRowExtras {
                    rollback_versions: Some(&rollbacks),
                    failure_notes: Some(&session.plugin_update_notes),
                    without_settings: Some(&without_settings),
                };
                plugin_rows_with_extras(&list, &languages, &session.available, &extras)
            };
            let outdated = rows.outdated;
            ctx.session.borrow_mut().installed = InstalledPlugins {
                statuses: list,
                rows,
            };
            ui.global::<PluginUpdates>()
                .set_count(i32::try_from(outdated).unwrap_or(i32::MAX));
            show_installed(ctx);
            outdated
        }
        Err(error) => {
            tracing::warn!(%error, "could not list the installed plugins");
            0
        }
    }
}

/// Each catalog plugin's language by internal name, for the installed rows (an installed plugin
/// keeps no language of its own).
fn catalog_languages(hits: &[PluginHit]) -> HashMap<String, String> {
    hits.iter()
        .filter_map(|hit| {
            let language = hit.plugin.language.as_deref()?.trim();
            (!language.is_empty()).then(|| (hit.plugin.internal_name.clone(), language.to_owned()))
        })
        .collect()
}

/// Updates the Home provider drop-downs (enabled `has_main_page == true` providers only) and
/// `has_installed_providers`. Keeps the current selection when still eligible, otherwise tries the
/// saved `home_provider` setting, then falls back to the first eligible Home provider.
pub(crate) fn sync_home_providers(ctx: &BridgeContext, ui: &CloudStream) -> Option<String> {
    let all = ctx.services.extensions.providers();
    let disabled = ctx
        .services
        .settings
        .disabled_providers()
        .unwrap_or_else(|error| {
            tracing::warn!(%error, "could not read disabled providers; checking all Home providers");
            Vec::new()
        });
    let eligible = home_providers(&all, &disabled);
    let names: Vec<String> = eligible.iter().map(|info| info.name.clone()).collect();
    let current = ui.get_selected_provider().to_string();
    let preferred = if names.contains(&current) {
        Some(current.clone())
    } else {
        ctx.services.settings.home_provider().ok().flatten()
    };
    let chosen = select_home_provider(&eligible, preferred.as_deref());
    let chosen_name = chosen.as_ref().map(|info| info.name.clone());
    let has_settings = chosen.as_ref().is_some_and(|info| info.has_settings);
    let with_settings: Vec<bool> = eligible.iter().map(|info| info.has_settings).collect();
    ui.set_has_installed_providers(!all.is_empty());
    ui.set_providers(string_model(names));
    let next = chosen_name.clone().unwrap_or_default();
    if current != next {
        ui.set_selected_provider(next.into());
    }
    let actions = ui.global::<HomeActions>();
    actions.set_has_settings(has_settings);
    actions.set_with_settings(ModelRc::new(VecModel::from(with_settings)));
    chosen_name
}

/// Syncs the top-right provider settings icon for `provider_name` (shown when `has_settings`).
pub(crate) fn sync_provider_has_settings(ctx: &BridgeContext, ui: &CloudStream, provider: &str) {
    let has_settings = ctx
        .services
        .extensions
        .providers()
        .into_iter()
        .find(|info| info.name == provider)
        .is_some_and(|info| info.has_settings);
    ui.global::<HomeActions>().set_has_settings(has_settings);
}

/// Refreshes the Home provider drop-downs after a plugin change; updates the hero banner if the
/// active Home provider changed.
pub(crate) fn refresh_providers(ctx: &BridgeContext, ui: &CloudStream) {
    let previous = ui.get_selected_provider().to_string();
    let next = sync_home_providers(ctx, ui).unwrap_or_default();
    if previous != next {
        show_continue_watching(ctx, ui);
    }
}
