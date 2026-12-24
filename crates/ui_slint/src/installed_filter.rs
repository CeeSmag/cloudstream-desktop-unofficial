//! Settings > Plugins: the installed plugins that fit the page's search, language and order. The
//! rules are the catalog's (`plugin_filter`), so one search line serves both lists; what only a
//! listing knows (language, size, description) comes from the catalog.

use std::collections::HashMap;

use app_services::{InstalledStatus, PluginHit};
use core_model::PluginListing;

use crate::plugin_filter::{filter_by, PluginQuery, PluginView};

/// The file names of the installed plugins that fit `query`, in the order to show them.
pub(crate) fn filter_installed(
    installed: &[InstalledStatus],
    catalog: &[PluginHit],
    query: &PluginQuery,
) -> Vec<String> {
    let listed: HashMap<&str, &PluginHit> = catalog
        .iter()
        .rev()
        .map(|hit| (hit.plugin.internal_name.as_str(), hit))
        .collect();
    let known: Vec<(String, PluginHit)> = installed
        .iter()
        .map(|status| {
            let listing = listed.get(status.extension.internal_name.as_str());
            (
                status.extension.file_name.clone(),
                hit_of(status, listing.copied()),
            )
        })
        .collect();
    let times: HashMap<String, i64> = installed
        .iter()
        .map(|status| {
            let extension = &status.extension;
            (extension.internal_name.clone(), extension.installed_at_ms)
        })
        .collect();
    let query = PluginQuery {
        view: PluginView::All,
        ..query.clone()
    };
    filter_by(&known, |(_, hit)| hit, &times, &query)
        .into_iter()
        .map(|(file, _)| file.clone())
        .collect()
}

/// What the catalog says about an installed plugin, else what its record says.
fn hit_of(status: &InstalledStatus, listing: Option<&PluginHit>) -> PluginHit {
    listing.cloned().unwrap_or_else(|| PluginHit {
        repository_url: status.extension.repository_url.clone().unwrap_or_default(),
        repository_name: String::new(),
        repository_icon_url: None,
        plugin: PluginListing {
            name: status.extension.internal_name.clone(),
            internal_name: status.extension.internal_name.clone(),
            ..PluginListing::default()
        },
    })
}

#[cfg(test)]
#[path = "installed_filter_tests.rs"]
mod tests;
