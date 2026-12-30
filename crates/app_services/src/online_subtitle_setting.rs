//! Whether missing subtitles are looked for online (Settings > Audio & subtitles > "Find missing
//! subtitles online").
//!
//! It governs what happens by itself. The entry in the player's Subtitles panel stays either way:
//! there the viewer asks for it.

use crate::{ServiceError, SettingsService};

const ONLINE_SUBTITLES_KEY: &str = "online_subtitles";

impl SettingsService {
    /// Whether subtitles that a video lacks are looked for online by themselves. On until the viewer
    /// switches it off; the look-up tells a third-party site which title is played.
    pub fn find_subtitles_online(&self) -> Result<bool, ServiceError> {
        self.flag(ONLINE_SUBTITLES_KEY)
    }

    /// Remembers whether subtitles that a video lacks are looked for online by themselves.
    pub fn set_find_subtitles_online(&self, enabled: bool) -> Result<(), ServiceError> {
        self.set_flag(ONLINE_SUBTITLES_KEY, enabled)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use storage::{Database, SettingsStore};

    use super::*;

    #[test]
    fn find_subtitles_online_is_on_until_switched_off_and_changes_no_other_switch() {
        let database = Arc::new(Database::open_in_memory().expect("memory db"));
        let service = SettingsService::new(SettingsStore::new(database));
        assert!(service.find_subtitles_online().expect("read"));
        service.set_find_subtitles_online(false).expect("set");
        assert!(!service.find_subtitles_online().expect("read"));
        assert!(service.auto_select_subtitles().expect("read"));
        assert!(service.skip_lookup().expect("read"));
        service.set_find_subtitles_online(true).expect("set");
        assert!(service.find_subtitles_online().expect("read"));
    }
}
