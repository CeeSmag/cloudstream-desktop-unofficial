//! Settings > Extensions > Plugins: the rows of the installed plugins.

use std::collections::HashMap;

use app_services::{plugin_update, PluginHit, PluginUpdate, ALWAYS_UPDATE_VERSION};
use slint::{ModelRc, VecModel};

use crate::icon_address::icon_address;
use crate::language_flag::language_display;
use crate::{PluginItem, PluginUpdateState};

/// The installed plugin rows and how many of them can be updated (the top-bar notice's count).
pub(crate) struct PluginRows {
    pub(crate) model: ModelRc<PluginItem>,
    pub(crate) outdated: usize,
}

/// Settings' installed plugins. One that is not a video plugin says so and why, and offers only
/// Remove; one not judged yet (installed before content types were recorded) shows as usual.
/// `languages` maps an internal name to the language its catalog listing names, shown as
/// "v7 · 🇬🇧 English" when known. `catalog` is what the repositories offer: a plugin with a newer
/// version there is marked and listed first (`docs/PLUGIN_UPDATES.md`); with no catalog (not
/// read yet, or offline) nothing is marked.
pub(crate) fn plugin_rows(
    installed: &[app_services::InstalledStatus],
    languages: &HashMap<String, String>,
    catalog: &[PluginHit],
) -> PluginRows {
    let mut rows: Vec<PluginItem> = installed
        .iter()
        .map(|status| plugin_row(status, languages, catalog))
        .collect();
    // Outdated plugins first; otherwise the order stays as recorded (the sort is stable).
    rows.sort_by_key(|row| row.update != PluginUpdateState::Outdated);
    let outdated = rows
        .iter()
        .filter(|row| row.update == PluginUpdateState::Outdated)
        .count();
    PluginRows {
        model: ModelRc::new(VecModel::from(rows)),
        outdated,
    }
}

fn plugin_row(
    status: &app_services::InstalledStatus,
    languages: &HashMap<String, String>,
    catalog: &[PluginHit],
) -> PluginItem {
    let ext = &status.extension;
    let note = match &status.support {
        app_services::Support::NotVideo(reason) => {
            format!("Not loaded: {reason}. You can remove it.")
        }
        app_services::Support::Supported | app_services::Support::Unknown => String::new(),
    };
    // A plugin that is not loaded is never offered an update: only Remove.
    let (update, latest) = if note.is_empty() {
        update_state(&plugin_update(ext, catalog))
    } else {
        (PluginUpdateState::Unknown, String::new())
    };
    PluginItem {
        name: ext.internal_name.clone().into(),
        detail: installed_detail(ext.version, languages.get(&ext.internal_name)).into(),
        file_name: ext.file_name.clone().into(),
        trusted: ext.trusted,
        supported: note.is_empty(),
        note: note.into(),
        icon_url: icon_address(ext.icon_url.as_deref())
            .unwrap_or_default()
            .into(),
        update,
        latest: latest.into(),
        ..PluginItem::default()
    }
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
