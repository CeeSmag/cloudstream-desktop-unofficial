//! Plugin and repository changes, run off the UI thread with a busy line.

use app_services::{
    format_update_failure, format_update_row_note, format_version_tag, outdated_plugins,
    plugin_update, PluginChangeRun, PluginHit, PluginUpdate, SecurityBlock, ServiceError,
    UiServices,
};
use core_model::InstalledExtension;

use crate::background_work::spawn_work;
use crate::ui_events::UiEvent;
use crate::CloudStream;

use super::bridge_context::BridgeContext;
use super::extension_catalog::{
    load_extensions_catalog, plugin_key, refresh_plugins, refresh_providers,
};
use super::home_loading::load_home;
use super::plugin_settings_pages::forget_pages;
use super::repository_discovery::watch_discovered_repositories;
use super::security_dialog::open_security_blocked;

enum ChangeOutcome {
    Done {
        message: String,
        notes: Vec<(String, Option<String>)>,
    },
    Failed {
        message: String,
        notes: Vec<(String, Option<String>)>,
    },
    SecurityBlocked {
        hit: Option<Box<PluginHit>>,
        block: Box<SecurityBlock>,
    },
}

impl ChangeOutcome {
    fn done(message: String) -> Self {
        Self::Done {
            message,
            notes: Vec::new(),
        }
    }

    fn failed(message: String) -> Self {
        Self::Failed {
            message,
            notes: Vec::new(),
        }
    }
}

type ExtensionChange = Box<dyn FnOnce(&UiServices) -> ChangeOutcome + Send>;

/// Installs the catalog plugin named `key` sandboxed (`trusted = false`).
pub(crate) fn install_plugin(ctx: &BridgeContext, key: &str) {
    let found = ctx
        .session
        .borrow()
        .available
        .iter()
        .find(|hit| plugin_key(hit) == key)
        .cloned();
    let Some(hit) = found else {
        return;
    };
    let busy = format!("Installing {}… (this can take a minute)", hit.plugin.name);
    run_change(
        ctx,
        &busy,
        true,
        Box::new(move |services| {
            let attempt = change_run(services).install(&hit);
            // The entry it was tried with last: the one to trust, if the viewer decides to.
            let hit = attempt.hit;
            match attempt.result {
                Ok(providers) => ChangeOutcome::done(format!(
                    "Installed {} ({} providers)",
                    hit.plugin.name,
                    providers.len()
                )),
                Err(ServiceError::SecurityBlocked(block)) => ChangeOutcome::SecurityBlocked {
                    hit: Some(Box::new(hit)),
                    block,
                },
                Err(error) => ChangeOutcome::failed(format!(
                    "{} could not be installed: {error}",
                    hit.plugin.name
                )),
            }
        }),
    );
}

/// Installs `hit` explicitly trusted after the user confirms the security warning modal.
pub(crate) fn install_plugin_trusted(ctx: &BridgeContext, hit: PluginHit) {
    let busy = format!(
        "Installing {} as trusted… (this can take a minute)",
        hit.plugin.name
    );
    run_change(
        ctx,
        &busy,
        true,
        Box::new(
            move |services| match change_run(services).install_trusted(&hit) {
                Ok(providers) => ChangeOutcome::done(format!(
                    "Installed {} as trusted ({} providers)",
                    hit.plugin.name,
                    providers.len()
                )),
                Err(ServiceError::SecurityBlocked(block)) => {
                    ChangeOutcome::SecurityBlocked { hit: None, block }
                }
                Err(error) => ChangeOutcome::failed(format!(
                    "{} could not be installed: {error}",
                    hit.plugin.name
                )),
            },
        ),
    );
}

pub(crate) fn add_repository(ctx: &BridgeContext, url: String) {
    if url.is_empty() {
        return;
    }
    run_change(
        ctx,
        "Adding the repository…",
        false,
        Box::new(move |services| match services.repositories.add(&url) {
            Ok(entry) => ChangeOutcome::done(format!("Added repository {}", entry.name)),
            Err(error) => ChangeOutcome::failed(format!("Repository failed: {error}")),
        }),
    );
}

pub(crate) fn remove_repository(ctx: &BridgeContext, url: String) {
    run_change(
        ctx,
        "Removing the repository…",
        false,
        Box::new(move |services| match services.repositories.remove(&url) {
            Ok(()) => ChangeOutcome::done("Repository removed".to_owned()),
            Err(error) => ChangeOutcome::failed(error.to_string()),
        }),
    );
}

pub(crate) fn apply_set_trusted(ctx: &BridgeContext, file: String, trusted: bool) {
    let busy = if trusted {
        "Trusting the plugin (reloading it)…"
    } else {
        "Sandboxing the plugin (reloading it)…"
    };
    run_change(
        ctx,
        busy,
        true,
        Box::new(move |services| {
            let extension = match installed_by_file(services, &file) {
                Ok(ext) => ext,
                Err(error) => return ChangeOutcome::failed(error),
            };
            match services.extensions.set_trusted(&extension, trusted) {
                Ok(()) => {
                    let mode = if trusted { "trusted" } else { "sandboxed" };
                    ChangeOutcome::done(format!("{} is {mode} now", extension.internal_name))
                }
                Err(ServiceError::SecurityBlocked(block)) => {
                    ChangeOutcome::SecurityBlocked { hit: None, block }
                }
                Err(error) => ChangeOutcome::failed(error.to_string()),
            }
        }),
    );
}

pub(crate) fn uninstall(ctx: &BridgeContext, file: String) {
    let pages = ctx.extras.borrow().page_browser.clone();
    run_change(
        ctx,
        "Removing the plugin…",
        false,
        Box::new(move |services| {
            let extension = match installed_by_file(services, &file) {
                Ok(ext) => ext,
                Err(error) => return ChangeOutcome::failed(error),
            };
            match services.extensions.uninstall(&extension) {
                Ok(()) => {
                    forget_pages(pages.as_ref(), &extension.file_name);
                    ChangeOutcome::Done {
                        message: format!("Removed {}", extension.internal_name),
                        notes: vec![(extension.file_name, None)],
                    }
                }
                Err(error) => ChangeOutcome::failed(error.to_string()),
            }
        }),
    );
}

/// Updates the installed plugin `file` to the newer version its repository offers
/// (`docs/PLUGIN_UPDATES.md`). If the new version fails, the old one is restored and kept.
pub(crate) fn update_plugin(ctx: &BridgeContext, file: &str) {
    let Some((extension, hit)) = outdated_plugin(ctx, file) else {
        tracing::debug!(file, "update pressed for a plugin with no newer version");
        return;
    };
    let from = format_version_tag(extension.version);
    let to = format_version_tag(hit.plugin.version);
    tracing::debug!(plugin = %extension.internal_name, from = extension.version, to = hit.plugin.version, "update pressed");
    let busy = format!(
        "Updating {} ({from} → {to})… (this can take a minute)",
        extension.internal_name
    );
    run_change(
        ctx,
        &busy,
        false,
        Box::new(move |services| {
            let file_name = extension.file_name.clone();
            match run_update(&mut change_run(services), &extension, &hit) {
                Ok(message) => ChangeOutcome::Done {
                    message,
                    notes: vec![(file_name, None)],
                },
                Err((message, row_note)) => ChangeOutcome::Failed {
                    message,
                    notes: vec![(file_name, row_note)],
                },
            }
        }),
    );
}

/// Reverts an installed plugin back to its archived previous working version (`v8 -> v7`).
pub(crate) fn revert_plugin(ctx: &BridgeContext, file: &str) {
    let file_owned = file.to_owned();
    let rollback = ctx.services.extensions.rollback_versions().remove(file);
    let Some(target_version) = rollback else {
        tracing::debug!(file, "revert pressed with no rollback snapshot");
        return;
    };
    let label = ctx
        .services
        .extensions
        .installed()
        .ok()
        .and_then(|list| list.into_iter().find(|e| e.file_name == file))
        .map(|e| e.internal_name)
        .unwrap_or_else(|| file.to_owned());
    let to = format_version_tag(target_version);
    let busy = format!("Reverting {label} to {to}… (this can take a minute)");
    run_change(
        ctx,
        &busy,
        false,
        Box::new(
            move |services| match services.extensions.rollback_version(&file_owned) {
                Ok(reverted) => ChangeOutcome::Done {
                    message: format!(
                        "Reverted {} to {}",
                        reverted.internal_name,
                        format_version_tag(reverted.version)
                    ),
                    notes: vec![(reverted.file_name, None)],
                },
                Err(error) => {
                    ChangeOutcome::failed(format!("Could not revert {label} to {to}: {error}"))
                }
            },
        ),
    );
}

/// Updates every installed plugin that has a newer version, one after another.
pub(crate) fn update_all_plugins(ctx: &BridgeContext) {
    let Ok(installed) = ctx.services.extensions.installed() else {
        return;
    };
    let pending: Vec<(InstalledExtension, PluginHit)> = {
        let session = ctx.session.borrow();
        outdated_plugins(&installed, &session.available)
            .into_iter()
            .map(|(extension, hit)| (extension.clone(), hit))
            .collect()
    };
    tracing::debug!(count = pending.len(), "update all pressed");
    if pending.is_empty() {
        return;
    }
    let busy = format!(
        "Updating {} plugins… (this can take a few minutes)",
        pending.len()
    );
    run_change(
        ctx,
        &busy,
        false,
        Box::new(move |services| run_update_all(services, &pending)),
    );
}

fn run_update_all(
    services: &UiServices,
    pending: &[(InstalledExtension, PluginHit)],
) -> ChangeOutcome {
    // One run for them all: a repository's list is read again at most once.
    let mut run = change_run(services);
    let mut failures = Vec::new();
    let mut notes = Vec::with_capacity(pending.len());
    for (extension, hit) in pending {
        let file = extension.file_name.clone();
        match run_update(&mut run, extension, hit) {
            Ok(_) => notes.push((file, None)),
            Err((message, row_note)) => {
                failures.push(message);
                notes.push((file, row_note));
            }
        }
    }
    update_all_outcome(pending.len(), &failures, notes)
}

/// The installed plugin `file` and the listing of its newer version, if it has one.
fn outdated_plugin(ctx: &BridgeContext, file: &str) -> Option<(InstalledExtension, PluginHit)> {
    let extension = ctx
        .services
        .extensions
        .installed()
        .ok()?
        .into_iter()
        .find(|known| known.file_name == file)?;
    match plugin_update(&extension, &ctx.session.borrow().available) {
        PluginUpdate::Outdated { hit, .. } => Some((extension, *hit)),
        PluginUpdate::UpToDate | PluginUpdate::Unknown => None,
    }
}

fn change_run(services: &UiServices) -> PluginChangeRun<'_> {
    PluginChangeRun::new(&services.extensions, &services.repositories)
}

/// Runs one update; returns the success notice or `(failure_notice, inline_row_note)`.
fn run_update(
    run: &mut PluginChangeRun<'_>,
    extension: &InstalledExtension,
    hit: &PluginHit,
) -> Result<String, (String, Option<String>)> {
    let name = &extension.internal_name;
    let from = format_version_tag(extension.version);
    match run.update(extension, hit) {
        // Not always the version that was offered: the author may have published another since.
        Ok(version) => {
            let to = format_version_tag(version);
            Ok(format!("Updated {name} ({from} → {to})"))
        }
        Err(rollback) => {
            let notice = format_update_failure(name, &rollback);
            let row_note = format_update_row_note(&rollback);
            tracing::warn!(plugin = %name, from = rollback.from_version, to = rollback.to_version, rollback = ?rollback.rollback, error = %rollback.cause, "plugin update failed");
            Err((notice, row_note))
        }
    }
}

fn update_all_outcome(
    total: usize,
    failures: &[String],
    notes: Vec<(String, Option<String>)>,
) -> ChangeOutcome {
    match failures.first() {
        None => ChangeOutcome::Done {
            message: format!("Updated {total} plugins"),
            notes,
        },
        Some(first) => ChangeOutcome::Failed {
            message: format!(
                "Updated {} of {total} plugins. {first}",
                total - failures.len()
            ),
            notes,
        },
    }
}

/// Applies per-plugin update fallback notes on the UI thread before rebuilding plugin rows.
pub(crate) fn apply_plugin_update_notes(
    ctx: &BridgeContext,
    updates: Vec<(String, Option<String>)>,
) {
    let mut session = ctx.session.borrow_mut();
    for (file, note) in updates {
        match note {
            Some(text) => {
                session.plugin_update_notes.insert(file, text);
            }
            None => {
                session.plugin_update_notes.remove(&file);
            }
        }
    }
}

/// Runs `change` in the background with `busy` on screen; [`show_change_done`] or
/// [`show_security_blocked`] follows.
fn run_change(ctx: &BridgeContext, busy: &str, watch_on_success: bool, change: ExtensionChange) {
    if let Some(ui) = ctx.window() {
        ui.set_extensions_busy(busy.into());
    }
    let services = ctx.owned_services();
    let sender = ctx.sender();
    spawn_work("extension-change", move || match change(&services) {
        ChangeOutcome::Done { message, notes } => sender.send(UiEvent::ExtensionChanged {
            message,
            watch_repositories: watch_on_success,
            update_notes: notes,
        }),
        ChangeOutcome::Failed { message, notes } => {
            tracing::warn!(%message, "an extension change failed");
            sender.send(UiEvent::ExtensionChanged {
                message,
                watch_repositories: false,
                update_notes: notes,
            });
        }
        ChangeOutcome::SecurityBlocked { hit, block } => {
            tracing::warn!(
                plugin = %block.plugin,
                can_trust = block.can_trust,
                summary = %block.short_summary(),
                "plugin blocked by security policy"
            );
            sender.send(UiEvent::ExtensionSecurityBlocked { hit, block });
        }
    });
}

/// Shows the structured security warning modal after a security refusal.
pub(crate) fn show_security_blocked(
    ctx: &BridgeContext,
    ui: &CloudStream,
    hit: Option<PluginHit>,
    block: SecurityBlock,
) {
    ui.set_extensions_busy("".into());
    refresh_plugins(ctx, ui);
    refresh_providers(ctx, ui);
    // The install may have had the list read again.
    load_extensions_catalog(ctx);
    open_security_blocked(ctx, ui, hit, block);
}

/// After a change: its message, then every list that depends on the plugins.
pub(crate) fn show_change_done(
    ctx: &BridgeContext,
    ui: &CloudStream,
    message: String,
    watch_repositories: bool,
) {
    super::layer_lifecycle::invalidate_page(ctx, page_cache::PageId::Settings);
    super::layer_lifecycle::invalidate_page(ctx, page_cache::PageId::Home);
    ui.set_extensions_busy("".into());
    ui.set_repo_url("".into());
    ui.set_app_notice(message.into());
    refresh_plugins(ctx, ui);
    refresh_providers(ctx, ui);
    load_extensions_catalog(ctx);
    load_home(ctx);
    if watch_repositories {
        watch_discovered_repositories(ctx);
    }
}

fn installed_by_file(services: &UiServices, file: &str) -> Result<InstalledExtension, String> {
    services
        .extensions
        .installed()
        .map_err(|error| error.to_string())?
        .into_iter()
        .find(|known| known.file_name == file)
        .ok_or_else(|| "that plugin is no longer installed".to_owned())
}

#[cfg(test)]
#[path = "extension_changes_window_tests.rs"]
mod window_tests;
