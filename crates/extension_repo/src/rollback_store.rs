//! Stores one previous working version of an updated plugin under `<extensions>/.rollback/` so the
//! viewer can manually revert (`v8 -> v7`) even if the new version loaded cleanly and misbehaved
//! later while browsing or playing.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use core_model::{FileDigest, InstalledExtension};

use crate::plugin_disk::{PluginDisk, RealDisk};
use crate::plugin_paths::STAGED_EXTENSION;
use crate::plugin_replacement::{rename_retrying, PluginBackup, StagedPlugin};
use crate::safe_file_name::{plugin_path_in, validate_installed_file_name};
use crate::RepoError;

/// Hidden subfolder inside `extensions_dir` holding rollback copies (never scanned as live `.cs3`).
const ROLLBACK_DIR: &str = ".rollback";
const META_EXTENSION: &str = "cs3.json";

/// Largest metadata file read: one record is far below this.
const MAX_METADATA_BYTES: u64 = 64 * 1024;

/// Manages one saved rollback snapshot per installed plugin file.
#[derive(Clone)]
pub struct RollbackStore {
    extensions_dir: PathBuf,
    disk: Arc<dyn PluginDisk>,
}

impl RollbackStore {
    /// Creates a rollback store scoped to `extensions_dir`, writing to the real disk.
    pub fn new(extensions_dir: PathBuf) -> Self {
        Self::with_disk(extensions_dir, Arc::new(RealDisk))
    }

    /// Creates a rollback store scoped to `extensions_dir`, writing through `disk`.
    pub fn with_disk(extensions_dir: PathBuf, disk: Arc<dyn PluginDisk>) -> Self {
        Self {
            extensions_dir,
            disk,
        }
    }

    /// Moves `backup` (the replaced `<file>.cs3.old`) into `.rollback/` with `previous` as its
    /// metadata. The metadata is written first, so a crash in between leaves `backup` in place
    /// and the archive incomplete (never offered); running it again finishes it.
    ///
    /// # Errors
    /// [`RepoError`] when a name is unsafe or a write fails.
    pub fn archive_backup(
        &self,
        backup: &Path,
        previous: &InstalledExtension,
    ) -> Result<(), RepoError> {
        let (file_path, meta_path) = self.entry_paths(&previous.file_name)?;
        let bytes = serde_json::to_vec(previous).map_err(|error| RepoError::Invalid {
            url: meta_path.display().to_string(),
            reason: error.to_string(),
        })?;
        self.disk.create_dir_all(&self.rollback_dir())?;
        self.disk.write_durably(&meta_path, &bytes)?;
        self.disk.rename_durably(backup, &file_path)
    }

    /// Copies the saved version of `file_name` to `staged` durably and returns its record and
    /// digest. A copy whose digest differs from the one recorded with it is removed and refused.
    ///
    /// # Errors
    /// [`RepoError`] when nothing is saved, the copy fails, or the saved copy is damaged.
    pub fn stage_copy(
        &self,
        file_name: &str,
        staged: &Path,
    ) -> Result<(InstalledExtension, FileDigest), RepoError> {
        let (archive_path, _) = self.entry_paths(file_name)?;
        let saved = self
            .peek(file_name)
            .ok_or_else(|| missing_archive(&archive_path))?;
        if !self.disk.copy_durably(&archive_path, staged)? {
            return Err(missing_archive(&archive_path));
        }
        let copied = self
            .disk
            .digest_of(staged)?
            .ok_or_else(|| missing_archive(staged))?;
        if saved.file_sha256.is_some_and(|recorded| recorded != copied) {
            self.disk.remove_durably(staged)?;
            return Err(RepoError::Invalid {
                url: archive_path.display().to_string(),
                reason: "the saved copy is damaged: its digest is not the one recorded".into(),
            });
        }
        Ok((saved, copied))
    }

    /// Deletes the saved version of `file_name` (metadata first, so it stops being offered at
    /// once); a missing entry is fine.
    ///
    /// # Errors
    /// [`RepoError`] when a name is unsafe or a file cannot be removed.
    pub fn forget(&self, file_name: &str) -> Result<(), RepoError> {
        let (file_path, meta_path) = self.entry_paths(file_name)?;
        self.disk.remove_durably(&meta_path)?;
        self.disk.remove_durably(&file_path)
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
        let bytes = self
            .disk
            .read_bounded(&meta_path, MAX_METADATA_BYTES)
            .ok()??;
        let parsed: InstalledExtension = serde_json::from_slice(&bytes).ok()?;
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
        let staged = StagedPlugin::new(staged_path.clone(), target, digest, Arc::clone(&self.disk));
        fs::copy(&archive_path, &staged_path).map_err(disk(&staged_path))?;
        Ok((staged, saved))
    }

    /// Removes any saved rollback `.cs3` and metadata for `file_name`; missing entries are ok.
    /// Best effort (uninstall): a failure is logged and the leftover is never offered once its
    /// metadata is gone.
    pub fn remove(&self, file_name: &str) {
        if let Err(error) = self.forget(file_name) {
            tracing::warn!(extension = %file_name, %error, "could not delete the saved revert copy");
        }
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
