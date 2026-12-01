//! Which language group of an anime opens first (Settings > Preferences > "Anime episodes").
//!
//! The official app's `display_sub_key` prefers Dubbed when a title has both; this app opens the
//! Subbed group unless the viewer chooses Dubbed (the owner's decision, written in the crate
//! README as an intentional deviation). A title the viewer already switched keeps that choice
//! (`LibraryService::dub_choice`).

use core_model::DubStatus;

use crate::{ServiceError, SettingsService};

const PREFERRED_DUB_KEY: &str = "preferred_dub";
const SHOW_DUB_BADGES_KEY: &str = "show_dub_badges";
const SHOW_SUB_BADGES_KEY: &str = "show_sub_badges";

/// The group opened by default when nothing else says.
const DEFAULT_DUB: DubStatus = DubStatus::Subbed;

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
}
