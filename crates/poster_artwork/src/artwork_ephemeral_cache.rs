//! Epoch-isolated ephemeral disk cache for Layer 3 (Details) artwork.
//!
//! Details artwork is stored in its own directory (`<data>/cache/details_artwork/`) with
//! epoch-prefixed filenames (`e{epoch}_{stable_key}.img`) and never writes into Layer 2's
//! persistent `<data>/artwork/` folder.
//!
//! Keeping an ephemeral disk tier while Details is open lets `Player -> Back to Details` restore
//! without network refetches. Calling [`EphemeralDiskStore::begin_clear`] on Details exit bumps
//! the epoch synchronously (zero UI-thread disk I/O), immediately preventing late workers from
//! writing files back, and [`EphemeralDiskStore::finish_clear`] removes every file outside the
//! currently active epoch (or every file when inactive) without racing a newly opened Details page.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

use core_model::stable_key;

/// Which disk cache tier an artwork request reads from and writes to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DiskCacheTier {
    /// Layer 2 Main-pages persistent cache (`<data>/artwork/`).
    #[default]
    Persistent,
    /// Layer 3 Details ephemeral cache (`<data>/cache/details_artwork/`), wiped on Details exit.
    Ephemeral,
    /// Never reads or writes any disk cache.
    None,
}

impl DiskCacheTier {
    /// Stronger tier wins when two callers coalesce on the same in-flight URL
    /// (`Persistent > Ephemeral > None`).
    pub(crate) fn merge(self, other: Self) -> Self {
        match (self, other) {
            (Self::Persistent, _) | (_, Self::Persistent) => Self::Persistent,
            (Self::Ephemeral, _) | (_, Self::Ephemeral) => Self::Ephemeral,
            (Self::None, Self::None) => Self::None,
        }
    }
}

#[derive(Debug, Default)]
struct EphemeralState {
    epoch: u64,
    active: bool,
}

/// Thread-safe, epoch-guarded ephemeral disk store for Layer 3 artwork.
pub(crate) struct EphemeralDiskStore {
    dir: Option<PathBuf>,
    state: Mutex<EphemeralState>,
}

impl EphemeralDiskStore {
    /// Creates a store backed by `dir` (or a no-op store when `dir` is `None`).
    pub(crate) fn new(dir: Option<PathBuf>) -> Self {
        Self {
            dir,
            state: Mutex::new(EphemeralState {
                epoch: 1,
                active: true,
            }),
        }
    }

    fn lock(&self) -> MutexGuard<'_, EphemeralState> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Returns `(epoch, active)` for tagging a newly enqueued ephemeral job.
    pub(crate) fn current_epoch(&self) -> Option<u64> {
        let state = self.lock();
        state.active.then_some(state.epoch)
    }

    /// Starts a fresh ephemeral session (e.g. opening a new Details page) and returns its epoch.
    pub(crate) fn open_session(&self) -> u64 {
        let mut state = self.lock();
        state.epoch += 1;
        state.active = true;
        state.epoch
    }

    /// Marks the ephemeral tier inactive and bumps the epoch synchronously without touching disk.
    /// Any in-flight worker carrying an earlier epoch is immediately prevented from writing.
    pub(crate) fn begin_clear(&self) -> u64 {
        let mut state = self.lock();
        state.epoch += 1;
        state.active = false;
        state.epoch
    }

    /// Removes every file in the ephemeral directory that does not belong to the currently active
    /// epoch (or every file when inactive). Safe to run on a background thread concurrently with
    /// a newly opened Details session.
    pub(crate) fn finish_clear(&self) -> usize {
        let Some(dir) = &self.dir else {
            return 0;
        };
        let keep_prefix = {
            let state = self.lock();
            state.active.then(|| epoch_prefix(state.epoch))
        };
        remove_stale_files(dir, keep_prefix.as_deref())
    }

    /// Synchronously marks inactive, bumps epoch, and removes all ephemeral files.
    pub(crate) fn clear_all(&self) -> usize {
        let Some(dir) = &self.dir else {
            return 0;
        };
        let mut state = self.lock();
        state.epoch += 1;
        state.active = false;
        remove_stale_files(dir, None)
    }

    /// Loads cached bytes for `url` if `job_epoch` is still the active epoch.
    pub(crate) fn load(&self, job_epoch: u64, url: &str) -> Option<Vec<u8>> {
        let dir = self.dir.as_ref()?;
        let path = {
            let state = self.lock();
            if !state.active || state.epoch != job_epoch {
                return None;
            }
            ephemeral_file(dir, job_epoch, url)
        };
        fs::read(&path).ok()
    }

    /// Saves `bytes` for `url` only if `job_epoch` is still the active epoch; check and rename
    /// execute under the epoch lock so a concurrent `begin_clear` cannot be defeated by a late
    /// worker.
    pub(crate) fn save_if_current(&self, job_epoch: u64, url: &str, bytes: &[u8]) -> bool {
        let Some(dir) = &self.dir else {
            return false;
        };
        let state = self.lock();
        if !state.active || state.epoch != job_epoch {
            return false;
        }
        let path = ephemeral_file(dir, job_epoch, url);
        let partial = path.with_extension("tmp");
        let written = fs::create_dir_all(dir)
            .and_then(|()| fs::write(&partial, bytes))
            .and_then(|()| fs::rename(&partial, &path));
        if let Err(error) = written {
            tracing::debug!(%error, "ephemeral artwork was not saved to disk");
            let _ignored = fs::remove_file(&partial);
            return false;
        }
        true
    }
}

fn epoch_prefix(epoch: u64) -> String {
    format!("e{epoch}_")
}

fn ephemeral_file(dir: &Path, epoch: u64, url: &str) -> PathBuf {
    dir.join(format!("e{epoch}_{}.img", stable_key(url)))
}

fn remove_stale_files(dir: &Path, keep_prefix: Option<&str>) -> usize {
    let Ok(entries) = fs::read_dir(dir) else {
        return 0;
    };
    let mut removed = 0;
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        if !meta.is_file() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        if let Some(prefix) = keep_prefix {
            if name.starts_with(prefix) {
                continue;
            }
        }
        if fs::remove_file(&path).is_ok() {
            removed += 1;
        }
    }
    removed
}
