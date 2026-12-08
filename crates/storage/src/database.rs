use std::path::Path;
use std::sync::{Mutex, MutexGuard, PoisonError};

use rusqlite::Connection;

use crate::schema_migrations::migrate;
use crate::StorageError;

/// A shared SQLite connection. Cheap to share behind an `Arc`.
pub struct Database {
    connection: Mutex<Connection>,
}

impl Database {
    /// Opens (creating if needed) the database file and migrates its schema.
    pub fn open(path: &Path) -> Result<Self, StorageError> {
        if let Some(folder) = path.parent() {
            std::fs::create_dir_all(folder).map_err(|source| StorageError::Io {
                path: folder.to_path_buf(),
                source,
            })?;
        }
        let connection = Connection::open(path).map_err(StorageError::sql("open database"))?;
        Self::prepared(connection)
    }

    /// Opens a throw-away in-memory database (tests, previews).
    pub fn open_in_memory() -> Result<Self, StorageError> {
        let connection =
            Connection::open_in_memory().map_err(StorageError::sql("open memory database"))?;
        Self::prepared(connection)
    }

    fn prepared(connection: Connection) -> Result<Self, StorageError> {
        // A committed statement must survive a power cut: plugin updates use one upsert as their
        // point of no return (docs/PLUGIN_UPDATES.md). FULL is SQLite's default; saying it here
        // keeps that a stated, tested guarantee rather than an accident of defaults.
        connection
            .pragma_update(None, "synchronous", "FULL")
            .map_err(StorageError::sql("set synchronous writes"))?;
        migrate(&connection).map_err(StorageError::sql("migrate schema"))?;
        Ok(Self {
            connection: Mutex::new(connection),
        })
    }

    /// Runs `body` with the connection, tagging failures with `operation`.
    pub(crate) fn with<R>(
        &self,
        operation: &'static str,
        body: impl FnOnce(&Connection) -> rusqlite::Result<R>,
    ) -> Result<R, StorageError> {
        let guard: MutexGuard<'_, Connection> = self
            .connection
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        body(&guard).map_err(StorageError::sql(operation))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// SQLite's `synchronous` levels: 2 = FULL, 3 = EXTRA.
    const SYNCHRONOUS_FULL: i64 = 2;

    #[test]
    fn open_commits_with_full_synchronous_writes() {
        let folder = std::env::temp_dir().join(format!("cs_storage_sync_{}", std::process::id()));
        let database = Database::open(&folder.join("cloudstream.db")).expect("open");
        let level: i64 = database
            .with("read synchronous", |connection| {
                connection.query_row("PRAGMA synchronous", [], |row| row.get(0))
            })
            .expect("read");
        assert!(level >= SYNCHRONOUS_FULL, "synchronous = {level}");
        drop(database);
        let _ = std::fs::remove_dir_all(folder);
    }
}
