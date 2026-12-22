use std::sync::Arc;

use core_model::{FileDigest, ProviderInfo};
use rusqlite::{params, OptionalExtension};

use crate::{Database, StorageError};

/// Longest saved provider list; a longer one is not kept and its plugin loads at every start.
const MAX_PROVIDERS_JSON_BYTES: usize = 1024 * 1024;

/// The providers each installed plugin registered at its latest load, so the app can offer them
/// at the next start without running the plugin.
///
/// A list counts only for the exact file it came from (its SHA-256) and the app version that read
/// it: a changed plugin or a new runtime may register something else.
#[derive(Clone)]
pub struct PluginProviderStore {
    database: Arc<Database>,
}

impl PluginProviderStore {
    /// Creates a store over a shared database.
    pub fn new(database: Arc<Database>) -> Self {
        Self { database }
    }

    /// Remembers `providers` as what the file `digest` registers under `app_version`.
    #[tracing::instrument(level = "trace", skip_all, fields(file_name = ?file_name), err)]
    pub fn save(
        &self,
        file_name: &str,
        digest: &FileDigest,
        app_version: &str,
        providers: &[ProviderInfo],
    ) -> Result<(), StorageError> {
        let json = match serde_json::to_string(providers) {
            Ok(json) if json.len() <= MAX_PROVIDERS_JSON_BYTES => json,
            Ok(json) => {
                tracing::warn!(extension = %file_name, bytes = json.len(), "provider list too long to keep");
                return self.remove(file_name);
            }
            Err(error) => {
                tracing::warn!(extension = %file_name, %error, "provider list could not be written");
                return self.remove(file_name);
            }
        };
        self.database.with("save plugin providers", |connection| {
            connection
                .execute(
                    "INSERT OR REPLACE INTO plugin_providers
                         (file_name, file_sha256, app_version, providers_json)
                     VALUES (?1, ?2, ?3, ?4)",
                    params![file_name, digest.to_hex(), app_version, json],
                )
                .map(drop)
        })
    }

    /// The providers saved for exactly this file and app version, if any.
    #[tracing::instrument(level = "trace", skip_all, fields(file_name = ?file_name), err)]
    pub fn get(
        &self,
        file_name: &str,
        digest: &FileDigest,
        app_version: &str,
    ) -> Result<Option<Vec<ProviderInfo>>, StorageError> {
        let json: Option<String> = self.database.with("read plugin providers", |connection| {
            connection
                .query_row(
                    "SELECT providers_json FROM plugin_providers
                     WHERE file_name = ?1 AND file_sha256 = ?2 AND app_version = ?3",
                    params![file_name, digest.to_hex(), app_version],
                    |row| row.get(0),
                )
                .optional()
        })?;
        Ok(json.and_then(|json| decode_providers(file_name, &json)))
    }

    /// Forgets the providers of a plugin.
    #[tracing::instrument(level = "trace", skip_all, fields(file_name = ?file_name), err)]
    pub fn remove(&self, file_name: &str) -> Result<(), StorageError> {
        self.database.with("remove plugin providers", |connection| {
            connection
                .execute(
                    "DELETE FROM plugin_providers WHERE file_name = ?1",
                    params![file_name],
                )
                .map(drop)
        })
    }
}

/// An unreadable list counts as none: the plugin is loaded and its list written again.
fn decode_providers(file_name: &str, json: &str) -> Option<Vec<ProviderInfo>> {
    match serde_json::from_str(json) {
        Ok(providers) => Some(providers),
        Err(error) => {
            tracing::warn!(extension = %file_name, %error, "unreadable saved providers; loading the plugin instead");
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILE: &str = "SampleCine.cs3";

    fn store() -> PluginProviderStore {
        PluginProviderStore::new(Arc::new(Database::open_in_memory().expect("memory db")))
    }

    fn provider(name: &str) -> ProviderInfo {
        ProviderInfo {
            name: name.to_owned(),
            main_url: "https://sample.test".to_owned(),
            has_main_page: true,
            ..ProviderInfo::default()
        }
    }

    #[test]
    fn saved_providers_read_back_for_the_same_file_and_version_only() {
        let store = store();
        let digest = FileDigest::from_bytes([1; 32]);
        let list = vec![provider("SampleCine"), provider("SampleCine-Anime")];
        store.save(FILE, &digest, "1.0", &list).expect("saves");
        assert_eq!(store.get(FILE, &digest, "1.0").expect("reads"), Some(list));
        let other = FileDigest::from_bytes([2; 32]);
        assert_eq!(store.get(FILE, &other, "1.0").expect("reads"), None);
        assert_eq!(store.get(FILE, &digest, "1.1").expect("reads"), None);
        assert_eq!(store.get("Other.cs3", &digest, "1.0").expect("reads"), None);
    }

    #[test]
    fn an_empty_list_is_known_and_differs_from_no_list() {
        let store = store();
        let digest = FileDigest::from_bytes([1; 32]);
        store.save(FILE, &digest, "1.0", &[]).expect("saves");
        assert_eq!(
            store.get(FILE, &digest, "1.0").expect("reads"),
            Some(Vec::new())
        );
        store.remove(FILE).expect("removes");
        assert_eq!(store.get(FILE, &digest, "1.0").expect("reads"), None);
    }

    #[test]
    fn a_list_that_is_too_long_is_not_kept_and_drops_the_old_one() {
        let store = store();
        let digest = FileDigest::from_bytes([1; 32]);
        store
            .save(FILE, &digest, "1.0", &[provider("A")])
            .expect("saves");
        let huge = provider(&"x".repeat(MAX_PROVIDERS_JSON_BYTES));
        store.save(FILE, &digest, "1.0", &[huge]).expect("no error");
        assert_eq!(store.get(FILE, &digest, "1.0").expect("reads"), None);
    }

    #[test]
    fn an_unreadable_list_counts_as_none() {
        assert_eq!(decode_providers(FILE, "not json"), None);
        assert_eq!(decode_providers(FILE, "{}"), None);
    }
}
