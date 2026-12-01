//! Which language group of an anime opens first (Settings > Preferences > "Anime episodes").
//!
//! The official app's `display_sub_key` prefers Dubbed when a title has both; this app opens the
//! Subbed group unless the viewer chooses Dubbed (the owner's decision, written in the crate
//! README as an intentional deviation). A title the viewer already switched keeps that choice
//! (`LibraryService::dub_choice`).

use core_model::DubStatus;

use crate::{ServiceError, SettingsService};

const PREFERRED_DUB_KEY: &str = "preferred_dub";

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
}
