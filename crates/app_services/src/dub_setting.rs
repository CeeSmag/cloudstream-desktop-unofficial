//! Which language group of an anime opens first (Settings > Home & titles > "Open anime in").
//!
//! The official app's `display_sub_key` prefers Dubbed when a title has both; this app opens the
//! Subbed group unless the viewer chooses Dubbed (the owner's decision, written in the crate
//! README as an intentional deviation). A title the viewer already switched keeps that choice
//! (`LibraryService::dub_choice`).

use core_model::{DubStatus, SearchResult};

use crate::{ServiceError, SettingsService};

const PREFERRED_DUB_KEY: &str = "preferred_dub";
const SHOW_DUB_BADGES_KEY: &str = "show_dub_badges";
const SHOW_SUB_BADGES_KEY: &str = "show_sub_badges";
const SEARCH_DUB_FILTER_KEY: &str = "search_dub_filter";

/// The group opened by default when nothing else says.
const DEFAULT_DUB: DubStatus = DubStatus::Subbed;

/// All statuses enabled in search by default (matching official `display_sub_key`).
const DEFAULT_SEARCH_DUB_FILTER: [DubStatus; 3] =
    [DubStatus::None, DubStatus::Subbed, DubStatus::Dubbed];

/// Whether `item` passes the search Sub/Dub filter (official `SearchFragment.filterSearchResponse`):
/// untagged/non-anime titles always pass; anime titles pass when any of their `dub_status` values
/// is in `active`.
pub fn matches_dub_filter(item: &SearchResult, active: &[DubStatus]) -> bool {
    item.dub_status.is_empty() || item.dub_status.iter().any(|status| active.contains(status))
}

impl SettingsService {
    /// The language group a title with both opens on: Subbed unless the viewer chose Dubbed.
    pub fn preferred_dub(&self) -> Result<DubStatus, ServiceError> {
        let stored = self.stored(PREFERRED_DUB_KEY)?;
        Ok(match stored.as_deref().map(DubStatus::from_group_key) {
            Some(DubStatus::Dubbed) => DubStatus::Dubbed,
            Some(DubStatus::Subbed | DubStatus::None) | None => DEFAULT_DUB,
        })
    }

    /// Remembers the viewer's default group; [`DubStatus::None`] is not a choice and resets it.
    pub fn set_preferred_dub(&self, dub: DubStatus) -> Result<(), ServiceError> {
        let kept = match dub {
            DubStatus::Dubbed => DubStatus::Dubbed,
            DubStatus::Subbed | DubStatus::None => DEFAULT_DUB,
        };
        self.store_value(PREFERRED_DUB_KEY, kept.as_key())
    }

    /// Whether anime poster tiles display the Dub badge (on by default, matching official `show_dub_key`).
    pub fn show_dub_badges(&self) -> Result<bool, ServiceError> {
        self.flag(SHOW_DUB_BADGES_KEY)
    }

    /// Remembers whether anime poster tiles display the Dub badge.
    pub fn set_show_dub_badges(&self, enabled: bool) -> Result<(), ServiceError> {
        self.set_flag(SHOW_DUB_BADGES_KEY, enabled)
    }

    /// Whether anime poster tiles display the Sub badge (on by default, matching official `show_sub_key`).
    pub fn show_sub_badges(&self) -> Result<bool, ServiceError> {
        self.flag(SHOW_SUB_BADGES_KEY)
    }

    /// Remembers whether anime poster tiles display the Sub badge.
    pub fn set_show_sub_badges(&self, enabled: bool) -> Result<(), ServiceError> {
        self.set_flag(SHOW_SUB_BADGES_KEY, enabled)
    }

    /// Which anime language statuses are shown in search results (all enabled by default).
    pub fn search_dub_filter(&self) -> Result<Vec<DubStatus>, ServiceError> {
        let Some(stored) = self.stored(SEARCH_DUB_FILTER_KEY)? else {
            return Ok(DEFAULT_SEARCH_DUB_FILTER.to_vec());
        };
        let mut active = Vec::new();
        for key in stored.split(',').filter(|part| !part.is_empty()) {
            if let Some(status) = DubStatus::parse_known(key) {
                if !active.contains(&status) {
                    active.push(status);
                }
            }
        }
        Ok(active)
    }

    /// Remembers which anime language statuses are shown in search results.
    pub fn set_search_dub_filter(&self, statuses: &[DubStatus]) -> Result<(), ServiceError> {
        let mut keys = Vec::new();
        for status in statuses {
            let key = status.as_key();
            if !keys.contains(&key) {
                keys.push(key);
            }
        }
        self.store_value(SEARCH_DUB_FILTER_KEY, &keys.join(","))
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use storage::{Database, SettingsStore};

    use super::*;

    fn settings() -> SettingsService {
        let database = Arc::new(Database::open_in_memory().expect("memory db"));
        SettingsService::new(SettingsStore::new(database))
    }

    #[test]
    fn preferred_dub_defaults_to_subbed() {
        assert_eq!(
            settings().preferred_dub().expect("reads"),
            DubStatus::Subbed
        );
    }

    #[test]
    fn preferred_dub_keeps_the_viewers_choice() {
        let settings = settings();
        settings
            .set_preferred_dub(DubStatus::Dubbed)
            .expect("saves");
        assert_eq!(settings.preferred_dub().expect("reads"), DubStatus::Dubbed);
        settings.set_preferred_dub(DubStatus::None).expect("saves");
        assert_eq!(settings.preferred_dub().expect("reads"), DubStatus::Subbed);
    }

    #[test]
    fn poster_dub_and_sub_badges_default_to_on_and_persist() {
        let settings = settings();
        assert!(settings.show_dub_badges().expect("reads"));
        assert!(settings.show_sub_badges().expect("reads"));
        settings.set_show_dub_badges(false).expect("saves");
        settings.set_show_sub_badges(false).expect("saves");
        assert!(!settings.show_dub_badges().expect("reads"));
        assert!(!settings.show_sub_badges().expect("reads"));
        settings.set_show_dub_badges(true).expect("saves");
        assert!(settings.show_dub_badges().expect("reads"));
    }

    #[test]
    fn search_dub_filter_defaults_to_all_statuses_and_persists() {
        let settings = settings();
        assert_eq!(
            settings.search_dub_filter().expect("reads"),
            vec![DubStatus::None, DubStatus::Subbed, DubStatus::Dubbed]
        );
        settings
            .set_search_dub_filter(&[DubStatus::Subbed, DubStatus::Subbed])
            .expect("saves");
        assert_eq!(
            settings.search_dub_filter().expect("reads"),
            vec![DubStatus::Subbed]
        );
        settings.set_search_dub_filter(&[]).expect("saves empty");
        assert!(settings.search_dub_filter().expect("reads").is_empty());
    }

    #[test]
    fn matches_dub_filter_keeps_untagged_titles_and_filters_anime_by_status() {
        let untagged = SearchResult::default();
        let sub_only = SearchResult {
            dub_status: vec![DubStatus::Subbed],
            ..SearchResult::default()
        };
        let both = SearchResult {
            dub_status: vec![DubStatus::Subbed, DubStatus::Dubbed],
            ..SearchResult::default()
        };
        assert!(matches_dub_filter(&untagged, &[]));
        assert!(!matches_dub_filter(&sub_only, &[DubStatus::Dubbed]));
        assert!(matches_dub_filter(&sub_only, &[DubStatus::Subbed]));
        assert!(matches_dub_filter(&both, &[DubStatus::Dubbed]));
        assert!(!matches_dub_filter(&both, &[]));
    }
}
