//! Stores one previous working version of an updated plugin under `<extensions>/.rollback/` so the
//! viewer can manually revert (`v8 -> v7`) even if the new version loaded cleanly and misbehaved
//! later while browsing or playing.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use core_model::InstalledExtension;

use crate::plugin_disk::{PluginDisk, RealDisk};
use crate::plugin_replacement::{
    remove_if_present, rename_retrying, PluginBackup, StagedPlugin, STAGED_EXTENSION,
};
use crate::safe_file_name::{plugin_path_in, validate_installed_file_name};
use crate::RepoError;

/// Hidden subfolder inside `extensions_dir` holding rollback copies (never scanned as live `.cs3`).
const ROLLBACK_DIR: &str = ".rollback";
const META_EXTENSION: &str = "cs3.json";

/// Manages one saved rollback snapshot per installed plugin file.
#[derive(Debug, Clone)]
pub struct RollbackStore {
    extensions_dir: PathBuf,
}

impl RollbackStore {
    /// Creates a rollback store scoped to `extensions_dir`.
    pub fn new(extensions_dir: PathBuf) -> Self {
        Self { extensions_dir }
    }

    /// Archives `backup` (`<file>.cs3.old`) together with `previous`'s metadata under `.rollback/`.
    pub fn save_from_backup(
        &self,
        backup: PluginBackup,
        previous: &InstalledExtension,
    ) -> Result<(), RepoError> {
        let (file_path, meta_path) = self.entry_paths(&previous.file_name)?;
        let dir = self.rollback_dir();
        fs::create_dir_all(&dir).map_err(disk(&dir))?;
        if !backup.archive_to(&file_path)? {
            return Ok(());
        }
        write_metadata_atomic(&meta_path, previous)
    }

    /// Returns the saved rollback record for `file_name` when both its `.cs3` copy and metadata
    /// exist and parse cleanly.
    pub fn peek(&self, file_name: &str) -> Option<InstalledExtension> {
        let (file_path, meta_path) = self.entry_paths(file_name).ok()?;
        if !file_path.is_file() || !meta_path.is_file() {
            return None;
        }
        let text = fs::read_to_string(&meta_path).ok()?;
        let parsed: InstalledExtension = serde_json::from_str(&text).ok()?;
        (parsed.file_name == file_name).then_some(parsed)
    }

    /// Maps every valid rollback snapshot's `file_name` to its saved version number.
    pub fn list_versions(&self) -> HashMap<String, i64> {
        let Ok(entries) = fs::read_dir(self.rollback_dir()) else {
            return HashMap::new();
        };
        let mut versions = HashMap::new();
        for entry in entries.flatten() {
            let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
                continue;
            };
            if name.ends_with(".cs3") {
                if let Some(saved) = self.peek(&name) {
                    versions.insert(name, saved.version);
                }
            }
        }
        versions
    }

    /// Stages the archived rollback `.cs3` next to the live file (`<stem>.cs3.part`) so reverting
    /// uses the exact same crash-atomic unload/replace/load flow as an update.
    pub fn stage_restore(
        &self,
        file_name: &str,
    ) -> Result<(StagedPlugin, InstalledExtension), RepoError> {
        let (archive_path, _) = self.entry_paths(file_name)?;
        let saved = self
            .peek(file_name)
            .ok_or_else(|| missing_archive(&archive_path))?;
        let target = plugin_path_in(&self.extensions_dir, file_name)?;
        let staged_path = target.with_extension(STAGED_EXTENSION);
        let digest = RealDisk
            .digest_of(&archive_path)?
            .ok_or_else(|| missing_archive(&archive_path))?;
        let staged = StagedPlugin::new(staged_path.clone(), target, digest);
        fs::copy(&archive_path, &staged_path).map_err(disk(&staged_path))?;
        Ok((staged, saved))
    }

    /// Removes any saved rollback `.cs3` and metadata for `file_name`; missing entries are ok.
    pub fn remove(&self, file_name: &str) {
        let Ok((file_path, meta_path)) = self.entry_paths(file_name) else {
            return;
        };
        let _ = remove_if_present(&file_path);
        let _ = remove_if_present(&meta_path);
    }

    fn rollback_dir(&self) -> PathBuf {
        self.extensions_dir.join(ROLLBACK_DIR)
    }

    fn entry_paths(&self, file_name: &str) -> Result<(PathBuf, PathBuf), RepoError> {
        validate_installed_file_name(file_name)?;
        let dir = self.rollback_dir();
        let file_path = dir.join(file_name);
        let meta_path = file_path.with_extension(META_EXTENSION);
        Ok((file_path, meta_path))
    }
}

fn write_metadata_atomic(path: &Path, record: &InstalledExtension) -> Result<(), RepoError> {
    let bytes = serde_json::to_vec(record).map_err(|error| RepoError::Disk {
        path: path.to_path_buf(),
        source: std::io::Error::other(error.to_string()),
    })?;
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, bytes).map_err(disk(&tmp))?;
    rename_retrying(&tmp, path)
}

fn disk(path: &Path) -> impl FnOnce(std::io::Error) -> RepoError {
    let path = path.to_path_buf();
    move |source| RepoError::Disk { path, source }
}

fn missing_archive(path: &Path) -> RepoError {
    RepoError::Disk {
        path: path.to_path_buf(),
        source: std::io::Error::new(
            std::io::ErrorKind::NotFound,
            "no rollback copy is saved for this plugin",
        ),
    }
}

#[cfg(test)]
#[path = "rollback_store_tests.rs"]
mod tests;
