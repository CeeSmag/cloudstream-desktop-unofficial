//! Replacing an installed plugin file with a newer download, keeping the old file until the new
//! one is known to load (`docs/PLUGIN_UPDATES.md`).
//!
//! The order is: download next to the installed file ([`StagedPlugin`]), let the caller unload the
//! running plugin, [`StagedPlugin::replace`] (the old file becomes a backup), let the caller load
//! the new one, then [`PluginBackup::discard`] or [`PluginBackup::restore`].

use std::fs;
use std::path::{Path, PathBuf};

use crate::RepoError;

/// File extension of a download waiting to replace an installed plugin.
pub(crate) const STAGED_EXTENSION: &str = "cs3.part";
/// File extension of the replaced plugin kept until the new one loads.
pub const BACKUP_EXTENSION: &str = "cs3.old";

/// A downloaded plugin waiting next to the installed one (`<name>.cs3.part`). Dropped without
/// [`Self::replace`], its file is removed.
#[derive(Debug)]
pub struct StagedPlugin {
    staged: PathBuf,
    target: PathBuf,
    is_placed: bool,
}

impl StagedPlugin {
    pub(crate) fn new(staged: PathBuf, target: PathBuf) -> Self {
        Self {
            staged,
            target,
            is_placed: false,
        }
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
            fs::rename(&self.target, &backup).map_err(disk(&backup))?;
        }
        if let Err(source) = fs::rename(&self.staged, &self.target) {
            if had_old {
                if let Err(error) = fs::rename(&backup, &self.target) {
                    tracing::error!(path = %self.target.display(), %error, "could not put the old plugin back");
                }
            }
            return Err(RepoError::Disk {
                path: self.target.clone(),
                source,
            });
        }
        self.is_placed = true;
        Ok(PluginBackup {
            backup: had_old.then_some(backup),
            target: self.target.clone(),
        })
    }
}

impl Drop for StagedPlugin {
    fn drop(&mut self) {
        if self.is_placed {
            return;
        }
        // Not replaced (an earlier step failed): the download is not wanted.
        if let Err(error) = remove_if_present(&self.staged) {
            tracing::warn!(%error, "could not remove an unused plugin download");
        }
    }
}

/// The plugin file that was replaced, kept until the new one is known to work.
#[derive(Debug)]
#[must_use = "discard or restore the backup"]
pub struct PluginBackup {
    /// `None` when nothing was installed before.
    backup: Option<PathBuf>,
    target: PathBuf,
}

impl PluginBackup {
    /// The new plugin works: the old file is deleted.
    pub fn discard(self) -> Result<(), RepoError> {
        match &self.backup {
            Some(backup) => remove_if_present(backup),
            None => Ok(()),
        }
    }

    /// The new plugin does not work: the old file goes back in place (or, when there was none,
    /// the new one is removed).
    pub fn restore(self) -> Result<(), RepoError> {
        match &self.backup {
            Some(backup) => fs::rename(backup, &self.target).map_err(disk(&self.target)),
            None => remove_if_present(&self.target),
        }
    }
}

fn remove_if_present(path: &Path) -> Result<(), RepoError> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(source) if source.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(source) => Err(RepoError::Disk {
            path: path.to_path_buf(),
            source,
        }),
    }
}

fn disk(path: &Path) -> impl FnOnce(std::io::Error) -> RepoError {
    let path = path.to_path_buf();
    move |source| RepoError::Disk { path, source }
}

#[cfg(test)]
#[path = "plugin_replacement_tests.rs"]
mod tests;
