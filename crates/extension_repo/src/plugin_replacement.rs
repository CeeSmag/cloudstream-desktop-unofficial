//! A plugin download waiting next to the installed file (`<name>.cs3.part`) and the file moves
//! that retry while Windows still holds a file a stopping plugin process had open.
//!
//! A change to an installed plugin hands the download over to its change journal
//! ([`StagedPlugin::hand_over`]); from then on recovery (`crate::plan_recovery`), not this guard,
//! decides what happens to it (`docs/PLUGIN_UPDATES.md`).

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use core_model::FileDigest;

use crate::plugin_disk::PluginDisk;
use crate::RepoError;

/// Retry count and backoff for transient file-lock errors (e.g. a terminating Windows JVM worker).
const LOCK_RETRY_ATTEMPTS: usize = 5;
const LOCK_RETRY_DELAY: Duration = Duration::from_millis(80);

/// A downloaded plugin waiting next to the installed one (`<name>.cs3.part`). Dropped without
/// [`Self::hand_over`] or [`Self::put_in_place`], its file is removed.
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

    /// Puts the download in place of the installed file, replacing it, with nothing kept: a plain
    /// install outside a journaled change (the repository tool and tests).
    ///
    /// # Errors
    /// [`RepoError::Disk`] when it cannot be moved; the download is then removed.
    pub fn put_in_place(mut self) -> Result<FileDigest, RepoError> {
        self.disk.rename_durably(&self.staged, &self.target)?;
        self.is_placed = true;
        Ok(self.digest)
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

#[cfg(test)]
#[path = "plugin_replacement_tests.rs"]
mod tests;
