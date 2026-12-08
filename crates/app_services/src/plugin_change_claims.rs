//! At most one change per plugin at a time, across threads and app windows (invariant I6 of
//! `docs/PLUGIN_UPDATES.md`).
//!
//! A [`ChangeClaim`] is taken by everything that changes, recovers or loads an installed plugin.
//! Lock order: the in-process claim first (a set of file names under a `Mutex` held only to add or
//! remove one name, with a `Condvar` to wait), then the window lock (an OS file lock on
//! `extensions/.locks/<file>.lock`, polled, so another CloudStream window changing the same plugin
//! is waited for). Both waits are bounded; dropping the claim releases them in reverse order.
//! Different plugins change in parallel.

use std::collections::HashSet;
use std::fs::{self, File, OpenOptions, TryLockError};
use std::path::Path;
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use crate::ServiceError;

/// Folder under `extensions/` holding one lock file per plugin (never scanned as a plugin).
const LOCK_DIR: &str = ".locks";

/// How long a claim waits, in this window and for another window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ClaimWaits {
    /// Longest wait for a change of the same plugin in this window (a change downloads and loads
    /// the plugin, each bounded by its own time limit).
    pub(crate) in_window: Duration,
    /// Longest wait for another window that is changing the same plugin.
    pub(crate) other_window: Duration,
    /// How often the other window's lock is tried again.
    pub(crate) poll: Duration,
}

impl ClaimWaits {
    /// The app's waits.
    pub(crate) const STANDARD: Self = Self {
        in_window: Duration::from_secs(10 * 60),
        other_window: Duration::from_secs(60),
        poll: Duration::from_millis(100),
    };
}

/// The plugins being changed in this window.
#[derive(Debug, Default)]
pub(crate) struct ChangeClaims {
    held: Mutex<HashSet<String>>,
    freed: Condvar,
}

/// The right to change one plugin; released when dropped.
#[must_use = "the plugin is only claimed while the claim lives"]
#[derive(Debug)]
pub(crate) struct ChangeClaim {
    // Fields drop in order: the window lock goes before the in-window claim (reverse of taking).
    _window: WindowLock,
    _in_window: InWindowClaim,
}

impl ChangeClaims {
    /// Claims `file_name`, waiting as `waits` allows.
    ///
    /// # Errors
    /// [`ServiceError::Busy`] when a change of the same plugin did not end in time, here or in
    /// another window; [`ServiceError::Repo`] when the lock file cannot be opened.
    pub(crate) fn claim(
        self: &Arc<Self>,
        extensions_dir: &Path,
        file_name: &str,
        waits: ClaimWaits,
    ) -> Result<ChangeClaim, ServiceError> {
        let in_window = self.claim_in_window(file_name, waits.in_window)?;
        let window = WindowLock::take(extensions_dir, file_name, waits)?;
        Ok(ChangeClaim {
            _window: window,
            _in_window: in_window,
        })
    }

    fn claim_in_window(
        self: &Arc<Self>,
        file_name: &str,
        wait: Duration,
    ) -> Result<InWindowClaim, ServiceError> {
        let deadline = Instant::now() + wait;
        let mut held = self.held.lock().unwrap_or_else(PoisonError::into_inner);
        while held.contains(file_name) {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err(busy(file_name, "in this window"));
            }
            held = self
                .freed
                .wait_timeout(held, left)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
        held.insert(file_name.to_owned());
        Ok(InWindowClaim {
            claims: Arc::clone(self),
            file_name: file_name.to_owned(),
        })
    }

    fn release(&self, file_name: &str) {
        self.held
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(file_name);
        self.freed.notify_all();
    }
}

#[derive(Debug)]
struct InWindowClaim {
    claims: Arc<ChangeClaims>,
    file_name: String,
}

impl Drop for InWindowClaim {
    fn drop(&mut self) {
        self.claims.release(&self.file_name);
    }
}

/// An exclusive OS lock on the plugin's lock file; released when dropped (and by the OS if the
/// window dies).
#[derive(Debug)]
struct WindowLock(File);

impl WindowLock {
    fn take(
        extensions_dir: &Path,
        file_name: &str,
        waits: ClaimWaits,
    ) -> Result<Self, ServiceError> {
        let dir = extensions_dir.join(LOCK_DIR);
        let path = dir.join(format!("{file_name}.lock"));
        let file = fs::create_dir_all(&dir)
            .and_then(|()| {
                OpenOptions::new()
                    .create(true)
                    .truncate(false)
                    .write(true)
                    .open(&path)
            })
            .map_err(|source| disk_error(&path, source))?;
        let deadline = Instant::now() + waits.other_window;
        loop {
            match file.try_lock() {
                Ok(()) => return Ok(Self(file)),
                Err(TryLockError::Error(source)) => return Err(disk_error(&path, source)),
                Err(TryLockError::WouldBlock) if Instant::now() >= deadline => {
                    return Err(busy(file_name, "in another CloudStream window"));
                }
                Err(TryLockError::WouldBlock) => thread::sleep(waits.poll),
            }
        }
    }
}

impl Drop for WindowLock {
    fn drop(&mut self) {
        if let Err(error) = self.0.unlock() {
            tracing::warn!(%error, "could not release a plugin lock file; closing it releases it");
        }
    }
}

fn busy(file_name: &str, place: &str) -> ServiceError {
    ServiceError::Busy(format!(
        "{file_name} is still being changed {place}; try again in a moment"
    ))
}

fn disk_error(path: &Path, source: std::io::Error) -> ServiceError {
    ServiceError::Repo(extension_repo::RepoError::Disk {
        path: path.to_path_buf(),
        source,
    })
}

#[cfg(test)]
#[path = "plugin_change_claims_tests.rs"]
mod tests;
