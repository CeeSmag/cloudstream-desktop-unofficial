//! Selecting and filtering providers that ship a Home page (`MainAPI.hasMainPage`).
//!
//! Matches official CloudStream (`AppContextUtils.filterProviderByPreferredMedia` with
//! `hasHomePageIsRequired = true`, `HomeFragment.selectHomepage`, `HomeViewModel.autoloadRepo`):
//! only enabled providers with `has_main_page == true` are eligible for Home, sorted
//! case-insensitively by name. Search-only providers (`has_main_page == false`) remain in
//! `ExtensionService::providers()` so Search and Browse continue to query them.

use core_model::ProviderInfo;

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

impl ExtensionService {
    /// Loaded, enabled providers that declare a Home page (`has_main_page == true`).
    pub fn home_providers(&self, disabled: &[String]) -> Vec<ProviderInfo> {
        home_providers(&self.providers(), disabled)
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
}
