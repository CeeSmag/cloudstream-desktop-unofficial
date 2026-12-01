use std::sync::Arc;

use core_model::DubStatus;
use rusqlite::{params, OptionalExtension};

use crate::{Database, StorageError};

/// The language group (dub status) the viewer last chose for each title.
#[derive(Clone)]
pub struct DubChoiceStore {
    database: Arc<Database>,
}

impl DubChoiceStore {
    /// Creates a store over a shared database.
    pub fn new(database: Arc<Database>) -> Self {
        Self { database }
    }

    /// Remembers `dub` for the title at `detail_url` of `provider`, replacing an earlier choice.
    #[tracing::instrument(level = "trace", skip_all, fields(provider = ?provider), err)]
    pub fn save(
        &self,
        provider: &str,
        detail_url: &str,
        dub: DubStatus,
    ) -> Result<(), StorageError> {
        self.database.with("save dub choice", |connection| {
            connection
                .execute(
                    "INSERT OR REPLACE INTO title_dub_choice (provider, detail_url, dub)
                     VALUES (?1, ?2, ?3)",
                    params![provider, detail_url, dub.as_key()],
                )
                .map(drop)
        })
    }

    /// The choice remembered for a title, if any.
    #[tracing::instrument(level = "trace", skip_all, fields(provider = ?provider), err)]
    pub fn get(&self, provider: &str, detail_url: &str) -> Result<Option<DubStatus>, StorageError> {
        let stored: Option<String> = self.database.with("read dub choice", |connection| {
            connection
                .query_row(
                    "SELECT dub FROM title_dub_choice WHERE provider = ?1 AND detail_url = ?2",
                    params![provider, detail_url],
                    |row| row.get(0),
                )
                .optional()
        })?;
        Ok(stored.as_deref().map(DubStatus::from_group_key))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn store() -> DubChoiceStore {
        DubChoiceStore::new(Arc::new(Database::open_in_memory().expect("memory db")))
    }

    #[test]
    fn dub_choice_unknown_title_has_none() {
        assert_eq!(store().get("P", "https://p/show").expect("reads"), None);
    }

    #[test]
    fn dub_choice_latest_save_wins_per_title() {
        let store = store();
        store
            .save("P", "https://p/show", DubStatus::Dubbed)
            .expect("saves");
        store
            .save("P", "https://p/show", DubStatus::Subbed)
            .expect("saves");
        store
            .save("P", "https://p/other", DubStatus::Dubbed)
            .expect("saves");
        assert_eq!(
            store.get("P", "https://p/show").expect("reads"),
            Some(DubStatus::Subbed)
        );
        assert_eq!(
            store.get("P", "https://p/other").expect("reads"),
            Some(DubStatus::Dubbed)
        );
        assert_eq!(store.get("Q", "https://p/show").expect("reads"), None);
    }
}
