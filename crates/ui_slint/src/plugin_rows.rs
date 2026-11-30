//! Settings > Extensions > Plugins: the rows of the installed plugins.

use std::collections::HashMap;

use slint::{ModelRc, VecModel};

use crate::icon_address::icon_address;
use crate::language_flag::language_display;
use crate::PluginItem;

/// Settings' installed plugins. One that is not a video plugin says so and why, and offers only
/// Remove; one not judged yet (installed before content types were recorded) shows as usual.
/// `languages` maps an internal name to the language its catalog listing names, shown as
/// "v7 · 🇬🇧 English" when known.
pub(crate) fn plugin_rows(
    installed: &[app_services::InstalledStatus],
    languages: &HashMap<String, String>,
) -> ModelRc<PluginItem> {
    let rows: Vec<PluginItem> = installed
        .iter()
        .map(|status| {
            let ext = &status.extension;
            let note = match &status.support {
                app_services::Support::NotVideo(reason) => {
                    format!("Not loaded: {reason}. You can remove it.")
                }
                app_services::Support::Supported | app_services::Support::Unknown => String::new(),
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
                ..PluginItem::default()
            }
        })
        .collect();
    ModelRc::new(VecModel::from(rows))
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
