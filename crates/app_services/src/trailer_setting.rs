//! Whether title pages offer trailers (Settings > Home & titles > "Trailers").
//!
//! The official app's `show_trailers_key`, on by default: when it is off, trailers are neither
//! extracted nor offered (`LoadResponse.isTrailersEnabled`).

use crate::{ServiceError, SettingsService};

const SHOW_TRAILERS_KEY: &str = "show_trailers";

impl SettingsService {
    /// Whether title pages look for their trailers and offer them. On until switched off.
    pub fn show_trailers(&self) -> Result<bool, ServiceError> {
        self.flag(SHOW_TRAILERS_KEY)
    }

    /// Remembers whether title pages offer trailers.
    pub fn set_show_trailers(&self, enabled: bool) -> Result<(), ServiceError> {
        self.set_flag(SHOW_TRAILERS_KEY, enabled)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use storage::{Database, SettingsStore};

    use super::*;

    fn service() -> SettingsService {
        let database = Arc::new(Database::open_in_memory().expect("memory db"));
        SettingsService::new(SettingsStore::new(database))
    }

    #[test]
    fn trailers_are_shown_until_switched_off_and_the_choice_is_kept() {
        let service = service();
        assert!(
            service.show_trailers().expect("read"),
            "on by default, as the official app"
        );
        service.set_show_trailers(false).expect("set");
        assert!(!service.show_trailers().expect("read"));
        service.set_show_trailers(true).expect("set");
        assert!(service.show_trailers().expect("read"));
    }
}
