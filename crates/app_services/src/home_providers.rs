//! Selecting and filtering providers that ship a Home page (`MainAPI.hasMainPage`).
//!
//! Matches official CloudStream (`AppContextUtils.filterProviderByPreferredMedia` with
//! `hasHomePageIsRequired = true`, `HomeFragment.selectHomepage`, `HomeViewModel.autoloadRepo`):
//! only enabled providers with `has_main_page == true` are eligible for Home, sorted
//! case-insensitively by name. Search-only providers (`has_main_page == false`) remain in
//! `ExtensionService::providers()` so Search and Browse continue to query them.

use std::collections::HashSet;
use std::sync::PoisonError;

use core_model::{HomePageSection, InstalledExtension, ProviderInfo, SearchResult};

use crate::ExtensionService;

/// Enabled providers that declare a Home page (`has_main_page == true`), sorted alphabetically.
pub fn home_providers(providers: &[ProviderInfo], disabled: &[String]) -> Vec<ProviderInfo> {
    let mut eligible: Vec<ProviderInfo> = providers
        .iter()
        .filter(|info| info.has_main_page && !disabled.iter().any(|name| name == &info.name))
        .cloned()
        .collect();
    eligible.sort_by(|left, right| {
        left.name
            .to_lowercase()
            .cmp(&right.name.to_lowercase())
            .then_with(|| left.name.cmp(&right.name))
    });
    eligible
}

/// Picks `preferred` when it is an eligible Home provider, otherwise the first eligible one.
pub fn select_home_provider(
    eligible: &[ProviderInfo],
    preferred: Option<&str>,
) -> Option<ProviderInfo> {
    let wanted = preferred.filter(|name| !name.is_empty());
    wanted
        .and_then(|name| eligible.iter().find(|info| info.name == name))
        .or_else(|| eligible.first())
        .cloned()
}

/// Deduplicates titles across `shelves` by `url`, deterministically shuffles them with `seed`,
/// and returns at most `limit` candidates for the Home featured hero preview (matching official
/// `HomeViewModel.load` preview sampling).
pub fn pick_preview_candidates(
    shelves: &[HomePageSection],
    seed: u64,
    limit: usize,
) -> Vec<SearchResult> {
    let mut seen = HashSet::new();
    let mut pool: Vec<SearchResult> = shelves
        .iter()
        .flat_map(|shelf| shelf.list.iter())
        .filter(|item| !item.url.is_empty() && seen.insert(item.url.clone()))
        .cloned()
        .collect();
    shuffle_with_seed(&mut pool, seed);
    pool.truncate(limit);
    pool
}

/// Fisher-Yates shuffle using splitmix64 so preview selection needs no external RNG crate and
/// stays reproducible in tests.
fn shuffle_with_seed<T>(items: &mut [T], seed: u64) {
    let mut state = seed.wrapping_add(0x9E37_79B9_7F4A_7C15);
    for upper in (1..items.len()).rev() {
        state = splitmix64(state);
        let swap_at = usize::try_from(state % ((upper as u64) + 1)).unwrap_or(0);
        items.swap(upper, swap_at);
    }
}

fn splitmix64(mut x: u64) -> u64 {
    x = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^ (x >> 31)
}

impl ExtensionService {
    /// Loaded, enabled providers that declare a Home page (`has_main_page == true`).
    pub fn home_providers(&self, disabled: &[String]) -> Vec<ProviderInfo> {
        home_providers(&self.providers(), disabled)
    }

    /// The installed extension file that registered `provider_name`, if known.
    pub fn extension_for_provider(&self, provider_name: &str) -> Option<InstalledExtension> {
        let file_name = self
            .provided_by
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .find(|(_, names)| names.iter().any(|name| name == provider_name))
            .map(|(file, _)| file.clone())?;
        self.installed
            .list()
            .ok()?
            .into_iter()
            .find(|ext| ext.file_name == file_name)
    }

    /// The installed plugin files that have no settings of their own: they registered providers and
    /// none of these comes with settings. A plugin without providers cannot say, so it is left out.
    pub fn plugins_without_settings(&self) -> HashSet<String> {
        let with_settings: HashSet<String> = self
            .providers()
            .into_iter()
            .filter(|provider| provider.has_settings)
            .map(|provider| provider.name)
            .collect();
        let provided_by = self
            .provided_by
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        provided_by
            .iter()
            .filter(|(_, names)| {
                !names.is_empty() && !names.iter().any(|name| with_settings.contains(name))
            })
            .map(|(file, _)| file.clone())
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn provider(name: &str, has_main_page: bool) -> ProviderInfo {
        ProviderInfo {
            name: name.to_owned(),
            has_main_page,
            ..ProviderInfo::default()
        }
    }

    #[test]
    fn home_providers_excludes_search_only_and_disabled_and_sorts_case_insensitively() {
        let all = vec![
            provider("ExampleSearchOnly", false),
            provider("zetaFlix", true),
            provider("DisabledCine", true),
            provider("AlphaStream", true),
        ];
        let disabled = vec!["DisabledCine".to_owned()];

        let names: Vec<String> = home_providers(&all, &disabled)
            .into_iter()
            .map(|info| info.name)
            .collect();

        assert_eq!(names, vec!["AlphaStream", "zetaFlix"]);
    }

    #[test]
    fn select_home_provider_keeps_valid_preference_and_falls_back_from_search_only() {
        let eligible = vec![provider("AlphaStream", true), provider("SampleCine", true)];

        let kept = select_home_provider(&eligible, Some("SampleCine")).expect("keeps valid");
        assert_eq!(kept.name, "SampleCine");

        let fallback =
            select_home_provider(&eligible, Some("ExampleSearchOnly")).expect("falls back");
        assert_eq!(fallback.name, "AlphaStream");

        let empty_pref = select_home_provider(&eligible, Some("")).expect("empty falls back");
        assert_eq!(empty_pref.name, "AlphaStream");

        assert!(select_home_provider(&[], Some("SampleCine")).is_none());
    }

    #[test]
    fn pick_preview_candidates_deduplicates_skips_empty_urls_and_respects_limit() {
        let item = |name: &str, url: &str| SearchResult {
            name: name.to_owned(),
            url: url.to_owned(),
            api_name: "SampleCine".to_owned(),
            ..SearchResult::default()
        };
        let shelves = vec![
            HomePageSection {
                name: "Trending".into(),
                list: vec![
                    item("Empty", ""),
                    item("Alpha", "https://example.test/a"),
                    item("Beta", "https://example.test/b"),
                ],
                is_horizontal_images: false,
            },
            HomePageSection {
                name: "Popular".into(),
                list: vec![
                    item("Alpha Dup", "https://example.test/a"),
                    item("Gamma", "https://example.test/c"),
                    item("Delta", "https://example.test/d"),
                ],
                is_horizontal_images: false,
            },
        ];

        let picked = pick_preview_candidates(&shelves, 42, 3);
        assert_eq!(picked.len(), 3);
        let urls: HashSet<&str> = picked.iter().map(|it| it.url.as_str()).collect();
        assert_eq!(urls.len(), 3, "no duplicate URLs");
        assert!(!urls.contains(""));
        assert_eq!(picked, pick_preview_candidates(&shelves, 42, 3));
    }
}
