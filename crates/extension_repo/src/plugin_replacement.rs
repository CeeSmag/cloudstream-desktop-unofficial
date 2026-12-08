//! Replacing an installed plugin file with a newer download, keeping the old file until the new
//! one is known to load (`docs/PLUGIN_UPDATES.md`).
//!
//! The order is: download next to the installed file ([`StagedPlugin`]), let the caller unload the
//! running plugin, [`StagedPlugin::replace`] (the old file becomes a backup), let the caller load
//! the new one, then [`PluginBackup::discard`], [`PluginBackup::archive_to`], or
//! [`PluginBackup::restore`]. Dropping a [`PluginBackup`] without finishing automatically restores
//! the old file, and [`recover_interrupted_backups`] restores any `.cs3.old` left by a crash.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::Duration;

use std::sync::Arc;

use core_model::FileDigest;

use crate::plugin_disk::PluginDisk;
use crate::plugin_paths::BACKUP_EXTENSION;
use crate::safe_file_name::validate_installed_file_name;
use crate::RepoError;

/// Retry count and backoff for transient file-lock errors (e.g. a terminating Windows JVM worker).
const LOCK_RETRY_ATTEMPTS: usize = 5;
const LOCK_RETRY_DELAY: Duration = Duration::from_millis(80);

/// One interrupted plugin update recovered from `<file>.cs3.old` on startup.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecoveredBackup {
    /// Safe `<stem>.cs3` filename that was restored from `.cs3.old`.
    pub file_name: String,
}

/// A downloaded plugin waiting next to the installed one (`<name>.cs3.part`). Dropped without
/// [`Self::replace`], its file is removed.
pub struct StagedPlugin {
    staged: PathBuf,
    target: PathBuf,
    digest: FileDigest,
    disk: Arc<dyn PluginDisk>,
    is_placed: bool,
}

impl std::fmt::Debug for StagedPlugin {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("StagedPlugin")
            .field("staged", &self.staged)
            .field("target", &self.target)
            .field("digest", &self.digest)
            .finish_non_exhaustive()
    }
}

impl StagedPlugin {
    pub(crate) fn new(
        staged: PathBuf,
        target: PathBuf,
        digest: FileDigest,
        disk: Arc<dyn PluginDisk>,
    ) -> Self {
        Self {
            staged,
            target,
            digest,
            disk,
            is_placed: false,
        }
    }

    /// Hands the staged file over to a change journal: from now on recovery, not this guard,
    /// removes it if the change does not finish.
    pub fn hand_over(mut self) -> FileDigest {
        self.is_placed = true;
        self.digest
    }

    /// The SHA-256 of the staged bytes.
    pub fn digest(&self) -> FileDigest {
        self.digest
    }

    /// Where the plugin will be installed.
    pub fn target(&self) -> &Path {
        &self.target
    }

    /// Puts the download in place of the installed file, which is kept as `<name>.cs3.old` (when
    /// there was one). If the download cannot be moved in, the old file is put back.
    pub fn replace(mut self) -> Result<PluginBackup, RepoError> {
        let backup = self.target.with_extension(BACKUP_EXTENSION);
        let had_old = self.target.exists();
        if had_old {
            remove_if_present(&backup)?;
            rename_retrying(&self.target, &backup)?;
        }
        if let Err(err) = rename_retrying(&self.staged, &self.target) {
            if had_old {
                if let Err(restore_err) = rename_retrying(&backup, &self.target) {
                    tracing::error!(path = %self.target.display(), %restore_err, "could not put the old plugin back");
                }
            }
            return Err(err);
        }
        self.is_placed = true;
        Ok(PluginBackup {
            backup: had_old.then_some(backup),
            target: self.target.clone(),
            completed: false,
        })
    }
}

impl Drop for StagedPlugin {
    fn drop(&mut self) {
        if self.is_placed {
            return;
        }
        // Not replaced (an earlier step failed): the download is not wanted.
        if let Err(error) = self.disk.remove_durably(&self.staged) {
            tracing::warn!(%error, "could not remove an unused plugin download");
        }
    }
}

/// The plugin file that was replaced, kept until the new one is known to work.
///
/// Panic-safe: if dropped without calling [`Self::discard`], [`Self::archive_to`], or
/// [`Self::restore`], `Drop` restores the old file back into place.
#[derive(Debug)]
#[must_use = "discard, archive, or restore the backup"]
pub struct PluginBackup {
    /// `None` when nothing was installed before.
    backup: Option<PathBuf>,
    target: PathBuf,
    completed: bool,
}

impl PluginBackup {
    /// The new plugin works: the old file is deleted.
    pub fn discard(mut self) -> Result<(), RepoError> {
        self.completed = true;
        match &self.backup {
            Some(backup) => remove_if_present(backup),
            None => Ok(()),
        }
    }

    /// The new plugin works: moves the old file to `destination` for one-click manual rollback.
    /// Returns `true` when a previous file was archived, `false` when nothing was installed before.
    pub fn archive_to(mut self, destination: &Path) -> Result<bool, RepoError> {
        self.completed = true;
        let Some(backup) = &self.backup else {
            return Ok(false);
        };
        if let Some(parent) = destination.parent() {
            fs::create_dir_all(parent).map_err(disk(parent))?;
        }
        remove_if_present(destination)?;
        rename_retrying(backup, destination)?;
        Ok(true)
    }

    /// The new plugin does not work: the old file goes back in place (or, when there was none,
    /// the new one is removed).
    pub fn restore(mut self) -> Result<(), RepoError> {
        self.completed = true;
        restore_paths(self.backup.as_deref(), &self.target)
    }
}

impl Drop for PluginBackup {
    fn drop(&mut self) {
        if self.completed {
            return;
        }
        if let Err(error) = restore_paths(self.backup.as_deref(), &self.target) {
            tracing::error!(path = %self.target.display(), %error, "could not auto-restore plugin backup on drop");
        }
    }
}

/// Restores any `.cs3.old` backups left behind by an interrupted update and removes stray
/// `.cs3.part` downloads in `extensions_dir`. Call once at startup before loading plugins.
pub fn recover_interrupted_backups(extensions_dir: &Path) -> Vec<RecoveredBackup> {
    let Ok(entries) = fs::read_dir(extensions_dir) else {
        return Vec::new();
    };
    let mut recovered = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if name.ends_with(".cs3.part") {
            let _ = remove_if_present(&path);
            continue;
        }
        if let Some(restored) = recover_one_backup(extensions_dir, &path, name) {
            recovered.push(restored);
        }
    }
    recovered
}

fn recover_one_backup(extensions_dir: &Path, backup: &Path, name: &str) -> Option<RecoveredBackup> {
    let stem = name.strip_suffix(".cs3.old")?;
    let file_name = format!("{stem}.cs3");
    if validate_installed_file_name(&file_name).is_err() {
        return None;
    }
    let target = extensions_dir.join(&file_name);
    match restore_paths(Some(backup), &target) {
        Ok(()) => {
            tracing::warn!(extension = %file_name, "recovered previous plugin version from interrupted update");
            Some(RecoveredBackup { file_name })
        }
        Err(error) => {
            tracing::error!(extension = %file_name, %error, "could not recover interrupted plugin backup");
            None
        }
    }
}

fn restore_paths(backup: Option<&Path>, target: &Path) -> Result<(), RepoError> {
    match backup {
        Some(old) => {
            // Remove the broken replacement first so Windows renames succeed cleanly.
            let _ = remove_if_present(target);
            rename_retrying(old, target)
        }
        None => remove_if_present(target),
    }
}

pub(crate) fn rename_retrying(from: &Path, to: &Path) -> Result<(), RepoError> {
    retry_on_lock(to, || fs::rename(from, to))
}

pub(crate) fn remove_if_present(path: &Path) -> Result<(), RepoError> {
    retry_on_lock(path, || match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(source) if source.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(source) => Err(source),
    })
}

fn retry_on_lock<F>(path: &Path, mut op: F) -> Result<(), RepoError>
where
    F: FnMut() -> io::Result<()>,
{
    for attempt in 0..LOCK_RETRY_ATTEMPTS {
        match op() {
            Ok(()) => return Ok(()),
            Err(source) if is_transient_lock(&source) && attempt + 1 < LOCK_RETRY_ATTEMPTS => {
                thread::sleep(LOCK_RETRY_DELAY);
            }
            Err(source) => {
                return Err(RepoError::Disk {
                    path: path.to_path_buf(),
                    source,
                });
            }
        }
    }
    Ok(())
}

fn is_transient_lock(error: &io::Error) -> bool {
    error.kind() == io::ErrorKind::PermissionDenied
        || matches!(error.raw_os_error(), Some(5 | 32 | 33))
}

fn disk(path: &Path) -> impl FnOnce(io::Error) -> RepoError {
    let path = path.to_path_buf();
    move |source| RepoError::Disk { path, source }
}

#[cfg(test)]
#[path = "plugin_replacement_tests.rs"]
mod tests;
