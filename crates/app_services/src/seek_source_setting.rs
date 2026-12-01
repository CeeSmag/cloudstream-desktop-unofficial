//! Whether the app may play sources that can't skip ahead (Settings > Preferences > "Sources that
//! can't skip ahead").
//!
//! Some hosts ignore HTTP ranges: such a source can be started or jumped in only by reading
//! everything before that point. On by default: they still play when nothing else works. The
//! official app has no such switch; it is the viewer's choice here (a written deviation).

use crate::{ServiceError, SettingsService};

const ALLOW_FROM_START_SOURCES_KEY: &str = "allow_from_start_sources";

impl SettingsService {
    /// Whether sources that can only be read from their start may be played. On until switched off.
    pub fn allow_from_start_sources(&self) -> Result<bool, ServiceError> {
        self.flag(ALLOW_FROM_START_SOURCES_KEY)
    }

    /// Remembers whether sources that can only be read from their start may be played.
    pub fn set_allow_from_start_sources(&self, allowed: bool) -> Result<(), ServiceError> {
        self.set_flag(ALLOW_FROM_START_SOURCES_KEY, allowed)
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
    fn sources_that_cant_skip_ahead_are_allowed_until_switched_off_and_the_choice_is_kept() {
        let service = service();
        assert!(service.allow_from_start_sources().expect("read"));
        service.set_allow_from_start_sources(false).expect("set");
        assert!(!service.allow_from_start_sources().expect("read"));
        service.set_allow_from_start_sources(true).expect("set");
        assert!(service.allow_from_start_sources().expect("read"));
    }

    #[test]
    fn sources_that_cant_skip_ahead_do_not_change_the_trailer_switch() {
        let service = service();
        service.set_allow_from_start_sources(false).expect("set");
        assert!(service.show_trailers().expect("read"));
    }
}
