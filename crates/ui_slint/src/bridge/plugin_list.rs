//! Settings > Plugins: one search, language and order over the installed plugins and over those the
//! repositories offer, the latter a page at a time.

use app_services::{InstalledStatus, PluginHit};
use slint::{ComponentHandle, ModelRc, VecModel};

use crate::installed_filter::filter_installed;
use crate::plugin_filter::{
    count_text, filter_plugins, hidden_text, language_choices, language_key_for_label, PluginQuery,
    PluginSort, PluginView,
};
use crate::plugin_rows::PluginRows;
use crate::posters::string_model;
use crate::ui_events::IconList;
use crate::{CloudStream, PluginList};

use super::bridge_context::BridgeContext;
use super::extension_catalog::available_row;
use super::icon_hydrate::hydrate_icons;

/// Plugins shown at first and added by each "Show more": whole rows in two, three or four columns.
const PAGE: usize = 60;
const ALL_LANGUAGES: &str = "All languages";

/// The installed plugins as last read, so that a search only sorts and filters.
#[derive(Default)]
pub(crate) struct InstalledPlugins {
    pub(crate) statuses: Vec<InstalledStatus>,
    pub(crate) rows: PluginRows,
}

pub(crate) fn wire_plugin_list(ctx: &BridgeContext, ui: &CloudStream) {
    let list = ui.global::<PluginList>();
    let c = ctx.clone();
    list.on_changed(move || {
        c.session.borrow_mut().plugin_page = PAGE;
        show_installed(&c);
        show_available(&c);
    });
    let c = ctx.clone();
    list.on_more(move || {
        c.session.borrow_mut().plugin_page += PAGE;
        show_available(&c);
    });
}

/// Fills the language list from a new catalog and shows its first page.
pub(crate) fn show_new_catalog(ctx: &BridgeContext, ui: &CloudStream) {
    let mut labels = vec![ALL_LANGUAGES.to_owned()];
    labels.extend(
        language_choices(&ctx.session.borrow().available)
            .into_iter()
            .map(|choice| choice.label),
    );
    ui.global::<PluginList>()
        .set_languages(string_model(labels));
    ctx.session.borrow_mut().plugin_page = PAGE;
    show_available(ctx);
}

/// Shows the installed plugins that fit the search, outdated ones first.
pub(crate) fn show_installed(ctx: &BridgeContext) {
    let Some(ui) = ctx.window() else {
        return;
    };
    let list = ui.global::<PluginList>();
    let session = ctx.session.borrow();
    let query = query_of(&list, &session.available);
    let files = filter_installed(&session.installed.statuses, &session.available, &query);
    let rows = session.installed.rows.arranged(&files);
    let total = session.installed.statuses.len();
    list.set_installed_total(i32::try_from(total).unwrap_or(i32::MAX));
    list.set_installed_text(count_text(rows.len(), total).into());
    drop(session);
    ui.set_plugins(ModelRc::new(VecModel::from(rows)));
    hydrate_icons(ctx, IconList::Installed);
}

/// Shows the plugins to install that fit the search, one page more at a time.
pub(crate) fn show_available(ctx: &BridgeContext) {
    let Some(ui) = ctx.window() else {
        return;
    };
    let session = ctx.session.borrow();
    let list = ui.global::<PluginList>();
    let query = query_of(&list, &session.available);
    let found = filter_plugins(&session.available, &session.installed_times, &query);
    let total = session
        .available
        .iter()
        .filter(|hit| {
            !session
                .installed_times
                .contains_key(&hit.plugin.internal_name)
        })
        .count();
    let rows: Vec<_> = found
        .iter()
        .take(session.plugin_page)
        .map(|hit| available_row(hit, &session.installed_times, true))
        .collect();
    list.set_has_more(found.len() > rows.len());
    list.set_available_text(count_text(found.len(), total).into());
    list.set_hidden_text(hidden_text(session.not_video_hidden).into());
    drop(session);
    ui.set_available_plugins(ModelRc::new(VecModel::from(rows)));
    hydrate_icons(ctx, IconList::Catalog);
}

/// What the search line asks of the plugins to install; the installed list ignores the view.
fn query_of(list: &PluginList<'_>, hits: &[PluginHit]) -> PluginQuery {
    PluginQuery {
        text: list.get_search().to_string(),
        language: language_key_for_label(hits, &list.get_language()),
        repository_url: String::new(),
        view: PluginView::NotInstalled,
        sort: sort_of(&list.get_sort()),
    }
}

/// The sort a drop-down label names.
pub(crate) fn sort_of(label: &str) -> PluginSort {
    match label {
        "Language" => PluginSort::Language,
        "Repository" => PluginSort::Repository,
        "Largest first" => PluginSort::Size,
        "Newest installed" => PluginSort::DateAdded,
        _ => PluginSort::Name,
    }
}

#[cfg(test)]
#[path = "plugin_list_window_tests.rs"]
mod window_tests;
