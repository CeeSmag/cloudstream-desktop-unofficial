//! Settings > Plugins: the tiles of the installed plugins.

use std::collections::{HashMap, HashSet};

use app_services::{
    format_version_tag, plugin_update, PluginHit, PluginUpdate, ALWAYS_UPDATE_VERSION,
};

use crate::icon_address::icon_address;
use crate::language_flag::language_display;
use crate::text_sanitize::clean_display_text;
use crate::{PluginItem, PluginUpdateState};

/// The installed plugin rows and how many of them can be updated (the top-bar notice's count).
#[derive(Default)]
pub(crate) struct PluginRows {
    pub(crate) rows: Vec<PluginItem>,
    pub(crate) outdated: usize,
}

impl PluginRows {
    /// The rows of the plugins in `files`, in that order, but outdated ones always first.
    pub(crate) fn arranged(&self, files: &[String]) -> Vec<PluginItem> {
        let mut rows: Vec<PluginItem> = files
            .iter()
            .filter_map(|file| self.rows.iter().find(|row| row.file_name == file.as_str()))
            .cloned()
            .collect();
        rows.sort_by_key(|row| row.update != PluginUpdateState::Outdated);
        rows
    }
}

/// Optional per-plugin rollback versions, update-failure notes and what has no settings, for [`plugin_rows_with_extras`].
#[derive(Default)]
pub(crate) struct PluginRowExtras<'a> {
    pub(crate) rollback_versions: Option<&'a HashMap<String, i64>>,
    pub(crate) failure_notes: Option<&'a HashMap<String, String>>,
    /// The files of plugins that have no settings of their own.
    pub(crate) without_settings: Option<&'a HashSet<String>>,
}

/// Settings' installed plugins. One that is not a video plugin says so and why, and offers only
/// Remove; one not judged yet (installed before content types were recorded) shows as usual.
/// `languages` maps an internal name to the language its catalog listing names, shown as
/// "v7 · 🇬🇧 English" when known. `catalog` is what the repositories offer: a plugin with a newer
/// version there is marked and listed first (`docs/PLUGIN_UPDATES.md`); with no catalog (not
/// read yet, or offline) nothing is marked.
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) fn plugin_rows(
    installed: &[app_services::InstalledStatus],
    languages: &HashMap<String, String>,
    catalog: &[PluginHit],
) -> PluginRows {
    plugin_rows_with_extras(installed, languages, catalog, &PluginRowExtras::default())
}

/// Like [`plugin_rows`], also projecting saved manual-rollback versions and inline fallback notes.
pub(crate) fn plugin_rows_with_extras(
    installed: &[app_services::InstalledStatus],
    languages: &HashMap<String, String>,
    catalog: &[PluginHit],
    extras: &PluginRowExtras<'_>,
) -> PluginRows {
    let mut rows: Vec<PluginItem> = installed
        .iter()
        .map(|status| plugin_row(status, languages, catalog, extras))
        .collect();
    // Outdated plugins first; otherwise the order stays as recorded (the sort is stable).
    rows.sort_by_key(|row| row.update != PluginUpdateState::Outdated);
    let outdated = rows
        .iter()
        .filter(|row| row.update == PluginUpdateState::Outdated)
        .count();
    PluginRows { rows, outdated }
}

fn plugin_row(
    status: &app_services::InstalledStatus,
    languages: &HashMap<String, String>,
    catalog: &[PluginHit],
    extras: &PluginRowExtras<'_>,
) -> PluginItem {
    let ext = &status.extension;
    let note = support_note(&status.support);
    let supported = note.is_empty();
    let (update, latest) = if supported {
        update_state(&plugin_update(ext, catalog))
    } else {
        (PluginUpdateState::Unknown, String::new())
    };
    let (rollback_version, update_note) = row_fallback_fields(&ext.file_name, supported, extras);
    let is_plain = extras
        .without_settings
        .is_some_and(|files| files.contains(&ext.file_name));
    PluginItem {
        has_settings: supported && !is_plain,
        name: display_name(&ext.internal_name, catalog).into(),
        detail: installed_detail(ext.version, languages.get(&ext.internal_name)).into(),
        file_name: ext.file_name.clone().into(),
        trusted: ext.trusted,
        supported,
        needs_reinstall: matches!(status.support, app_services::Support::NeedsReinstall(_)),
        note: note.into(),
        icon_url: icon_address(ext.icon_url.as_deref())
            .unwrap_or_default()
            .into(),
        update,
        latest: latest.into(),
        rollback_version: rollback_version.into(),
        update_note: update_note.into(),
        ..PluginItem::default()
    }
}

/// The name the plugin's listing gives it, so that it reads the same installed and offered; its
/// internal name when no repository lists it.
fn display_name(internal_name: &str, catalog: &[PluginHit]) -> String {
    catalog
        .iter()
        .find(|hit| hit.plugin.internal_name == internal_name)
        .map(|hit| clean_display_text(&hit.plugin.name))
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| internal_name.to_owned())
}

fn support_note(support: &app_services::Support) -> String {
    match support {
        app_services::Support::NotVideo(reason) => {
            format!("Not loaded: {reason}. You can remove it.")
        }
        app_services::Support::NeedsReinstall(reason) => {
            format!("Needs reinstalling: {reason}. Remove it, then install it again.")
        }
        app_services::Support::Supported | app_services::Support::Unknown => String::new(),
    }
}

fn row_fallback_fields(
    file_name: &str,
    supported: bool,
    extras: &PluginRowExtras<'_>,
) -> (String, String) {
    if !supported {
        return (String::new(), String::new());
    }
    let rollback = extras
        .rollback_versions
        .and_then(|map| map.get(file_name))
        .map(|version| format_version_tag(*version))
        .unwrap_or_default();
    let note = extras
        .failure_notes
        .and_then(|map| map.get(file_name))
        .cloned()
        .unwrap_or_default();
    (rollback, note)
}

/// The row's state and the version an update installs ("v5"; "latest" for a listing that always
/// updates).
fn update_state(update: &PluginUpdate) -> (PluginUpdateState, String) {
    match update {
        PluginUpdate::Outdated { latest, .. } if *latest == ALWAYS_UPDATE_VERSION => {
            (PluginUpdateState::Outdated, "latest".to_owned())
        }
        PluginUpdate::Outdated { latest, .. } => {
            (PluginUpdateState::Outdated, format!("v{latest}"))
        }
        PluginUpdate::UpToDate => (PluginUpdateState::UpToDate, String::new()),
        PluginUpdate::Unknown => (PluginUpdateState::Unknown, String::new()),
    }
}

/// "v7", or "v7 · 🇬🇧 English" when the language is known.
fn installed_detail(version: i64, language: Option<&String>) -> String {
    match language {
        Some(language) => format!("v{version} · {}", language_display(language)),
        None => format!("v{version}"),
    }
}

#[cfg(test)]
#[path = "plugin_rows_tests.rs"]
mod tests;
