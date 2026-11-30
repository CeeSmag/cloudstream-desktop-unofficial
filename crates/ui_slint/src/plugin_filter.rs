//! The Extensions page's plugin list: search, language filter, repository scope, installed filter,
//! and sort (Name, Language, Size, Date added).
//!
//! Ported from the old app (`pluginCatalog.ts`, `pluginSort.ts`). A search looks through the name,
//! description, authors, language and repository; plugins with the search in their name come
//! before those that only mention it.

use std::cmp::{Ordering, Reverse};
use std::collections::HashMap;

use app_services::PluginHit;

use crate::language_flag::{language_display, language_key, language_sort_name};

/// Which plugins the list shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum PluginView {
    #[default]
    All,
    NotInstalled,
    Installed,
}

/// How the list is ordered (a search orders by match first).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum PluginSort {
    #[default]
    Name,
    Language,
    /// Biggest first; unknown sizes last.
    Size,
    /// Most recently installed first; installed with unknown date next; not-installed last.
    DateAdded,
}

/// What the viewer narrowed the list to.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct PluginQuery {
    pub(crate) text: String,
    /// A language key (`language_key`: `en`, `hi`…); empty for every language.
    pub(crate) language: String,
    /// Repository URL to scope to; empty for all repositories.
    pub(crate) repository_url: String,
    pub(crate) view: PluginView,
    pub(crate) sort: PluginSort,
}

/// The plugins that fit `query`, in the order to show them.
/// `installed` maps each installed plugin's internal name to its `installed_at_ms` timestamp.
pub(crate) fn filter_plugins<'a>(
    hits: &'a [PluginHit],
    installed: &HashMap<String, i64>,
    query: &PluginQuery,
) -> Vec<&'a PluginHit> {
    let is_installed = |hit: &PluginHit| installed.contains_key(&hit.plugin.internal_name);
    let mut kept: Vec<&PluginHit> = hits
        .iter()
        .filter(|hit| query.repository_url.is_empty() || hit.repository_url == query.repository_url)
        .filter(|hit| match query.view {
            PluginView::All => true,
            PluginView::NotInstalled => !is_installed(hit),
            PluginView::Installed => is_installed(hit),
        })
        .filter(|hit| query.language.is_empty() || language_key_of(hit) == query.language)
        .collect();
    kept.sort_by(|a, b| compare(a, b, installed, query.sort));
    let whole = query.text.trim().to_lowercase();
    let words: Vec<&str> = whole.split_whitespace().collect();
    if words.is_empty() {
        return kept;
    }
    let mut ranked: Vec<(u8, &PluginHit)> = kept
        .into_iter()
        .filter_map(|hit| rank_of(hit, &whole, &words).map(|rank| (rank, hit)))
        .collect();
    ranked.sort_by_key(|(rank, _)| *rank);
    ranked.into_iter().map(|(_, hit)| hit).collect()
}

/// One entry of the language drop-down.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct LanguageChoice {
    /// What the filter compares (`language_key`).
    pub(crate) key: String,
    /// What the viewer sees: "🇬🇧 English", or the code when unknown.
    pub(crate) label: String,
}

/// The languages the plugins are in, each once, ordered by name as the official app does
/// (the flag is not part of the order).
pub(crate) fn language_choices(hits: &[PluginHit]) -> Vec<LanguageChoice> {
    let mut keys: Vec<String> = hits
        .iter()
        .map(language_key_of)
        .filter(|key| !key.is_empty())
        .collect();
    keys.sort_by_cached_key(|key| (language_sort_name(key), key.clone()));
    keys.dedup();
    keys.into_iter()
        .map(|key| LanguageChoice {
            label: language_display(&key),
            key,
        })
        .collect()
}

/// The language key a drop-down label stands for; empty (every language) when no language of
/// `hits` has that label, such as "All languages".
pub(crate) fn language_key_for_label(hits: &[PluginHit], label: &str) -> String {
    language_choices(hits)
        .into_iter()
        .find(|choice| choice.label == label)
        .map(|choice| choice.key)
        .unwrap_or_default()
}

/// The list's count ("12 of 732"), noting how many non-video plugins the catalog left out
/// ("12 of 732 · 35 non-video hidden"). Empty while there is no catalog.
pub(crate) fn catalog_count_text(shown: usize, total: usize, not_video_hidden: usize) -> String {
    if total == 0 && not_video_hidden == 0 {
        return String::new();
    }
    let count = format!("{shown} of {total}");
    if not_video_hidden == 0 {
        count
    } else {
        format!("{count} · {not_video_hidden} non-video hidden")
    }
}

/// Readable file size (`6929` → `"6.8 KB"`), or `None` when unknown.
pub(crate) fn format_file_size(bytes: Option<u64>) -> Option<String> {
    let bytes = bytes?;
    if bytes < 1024 {
        return Some(format!("{bytes} B"));
    }
    if bytes < 1024 * 1024 {
        return Some(format!("{:.1} KB", bytes as f64 / 1024.0));
    }
    Some(format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0)))
}

fn language_of(hit: &PluginHit) -> String {
    hit.plugin
        .language
        .as_deref()
        .unwrap_or_default()
        .trim()
        .to_lowercase()
}

fn language_key_of(hit: &PluginHit) -> String {
    language_key(&language_of(hit))
}

fn compare(
    a: &PluginHit,
    b: &PluginHit,
    installed: &HashMap<String, i64>,
    sort: PluginSort,
) -> Ordering {
    let by_name = || {
        a.plugin
            .name
            .to_lowercase()
            .cmp(&b.plugin.name.to_lowercase())
    };
    match sort {
        PluginSort::Name => by_name(),
        PluginSort::Language => {
            let language = |hit: &PluginHit| language_sort_name(&language_of(hit));
            language(a).cmp(&language(b)).then_with(by_name)
        }
        PluginSort::Size => {
            let size = |hit: &PluginHit| Reverse(hit.plugin.file_size);
            size(a).cmp(&size(b)).then_with(by_name)
        }
        PluginSort::DateAdded => installed_date_key(a, installed)
            .cmp(&installed_date_key(b, installed))
            .then_with(by_name),
    }
}

fn installed_date_key(hit: &PluginHit, installed: &HashMap<String, i64>) -> (u8, Reverse<i64>) {
    match installed.get(&hit.plugin.internal_name).copied() {
        Some(ts) if ts > 0 => (0, Reverse(ts)),
        Some(_) => (1, Reverse(0)),
        None => (2, Reverse(0)),
    }
}

/// 0: the whole search is in the name; 1: every word is in the name; 2: every word is somewhere.
fn rank_of(hit: &PluginHit, whole: &str, words: &[&str]) -> Option<u8> {
    let plugin = &hit.plugin;
    let name = format!("{} {}", plugin.name, plugin.internal_name).to_lowercase();
    if name.contains(whole) {
        return Some(0);
    }
    if words.iter().all(|word| name.contains(word)) {
        return Some(1);
    }
    let everything = [
        name,
        plugin.description.clone().unwrap_or_default(),
        plugin.authors.join(" "),
        plugin.language.clone().unwrap_or_default(),
        hit.repository_name.clone(),
    ]
    .join(" ")
    .to_lowercase();
    words
        .iter()
        .all(|word| everything.contains(word))
        .then_some(2)
}

#[cfg(test)]
#[path = "plugin_filter_tests.rs"]
mod tests;
