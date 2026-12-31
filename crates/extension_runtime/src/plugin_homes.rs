//! In which of the two folders each plugin's data lies, and bringing it to the other one when the viewer
//! trusts the plugin or takes that back (`plugin_data_move.rs`).
//!
//! It is written down per plugin beside the trusted plugins' data, where no untrusted plugin can change it.
//! Nothing written down means: with the untrusted plugins, where all data was before there were two folders.
//!
//! A plugin's process holds a shared lock on its plugin's note as long as it may run, and a move holds the
//! only one. So data never moves away from under a process, also not one of another window of the app.

use std::fs::{File, OpenOptions, TryLockError};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use extension_api::GatewayError;
use serde::{Deserialize, Serialize};

use crate::plugin_data_move::{bring, DataSides};
use crate::plugin_folders::Side;

/// How long a start waits for another window that runs the same plugin with other rights, or moves its data.
const OTHER_WINDOW_WAIT: Duration = Duration::from_secs(15);
const POLL: Duration = Duration::from_millis(if cfg!(test) { 1 } else { 50 });

/// Where one plugin's data lies.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Home {
    /// The side whose data counts.
    pub(crate) side: Side,
    /// The other side may hold a copy that is old or not finished, and is to be cleaned.
    pub(crate) leftovers: bool,
}

/// The file that says where one plugin's data lies.
pub(crate) struct HomeNote(PathBuf);

impl HomeNote {
    pub(crate) fn new(path: PathBuf) -> Self {
        Self(path)
    }

    pub(crate) fn read(&self) -> Home {
        let unmoved = Home {
            side: Side::Untrusted,
            leftovers: false,
        };
        let text = match std::fs::read_to_string(&self.0) {
            Ok(text) => text,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return unmoved,
            Err(error) => {
                tracing::warn!(note = %self.0.display(), %error, "where a plugin's data lies cannot be read");
                return unmoved;
            }
        };
        serde_json::from_str(&text).unwrap_or_else(|error| {
            tracing::warn!(note = %self.0.display(), %error, "where a plugin's data lies is not readable any more");
            unmoved
        })
    }

    /// Written whole or not at all, and on the disk when this returns.
    pub(crate) fn write(&self, home: Home) -> Result<(), GatewayError> {
        let part = self.0.with_extension("part");
        let write = || {
            let mut file = File::create(&part)?;
            file.write_all(serde_json::to_string(&home)?.as_bytes())?;
            file.sync_all()?;
            drop(file);
            std::fs::rename(&part, &self.0)
        };
        write().map_err(|error| disk_error(&self.0, &error))
    }
}

/// While this lives, the plugin's data stays where it is.
#[derive(Debug)]
pub(crate) struct HomeLease(Mutex<Option<File>>);

impl HomeLease {
    /// The process has ended: its plugin's data may move.
    pub(crate) fn release(&self) {
        drop(self.0.lock().unwrap_or_else(PoisonError::into_inner).take());
    }
}

/// The homes of all plugins of one data folder.
pub(crate) struct PluginHomes {
    folder: PathBuf,
    sides: Box<dyn DataSides>,
    wait: Duration,
}

impl PluginHomes {
    pub(crate) fn new(folder: PathBuf, sides: Box<dyn DataSides>) -> Self {
        Self {
            folder,
            sides,
            wait: OTHER_WINDOW_WAIT,
        }
    }

    #[cfg(test)]
    pub(crate) fn waiting(mut self, wait: Duration) -> Self {
        self.wait = wait;
        self
    }

    /// The plugin at `plugin` is about to be removed: what a change of sides left behind goes now, while the
    /// plugin's file still tells whose it is. What counts is kept, for when the plugin is installed again.
    pub(crate) fn tidy(&self, plugin: &Path) {
        let home = self.note(plugin).read();
        if !home.leftovers {
            return;
        }
        if let Err(error) = self.settle(plugin, home.side) {
            tracing::warn!(plugin = %plugin.display(), %error, "old data of a removed plugin stay behind");
        }
    }

    fn note(&self, plugin: &Path) -> HomeNote {
        let name = plugin.file_stem().unwrap_or_default().to_string_lossy();
        HomeNote::new(self.folder.join(format!("{name}.json")))
    }

    /// Sees to it that what the plugin at `plugin` stored lies on `side`, and keeps it there until the
    /// returned lease ends. Usually it does already, and this only reads a small file.
    ///
    /// # Errors
    /// The data could not be brought over; it is still complete where it was, and the next start tries again.
    /// Or another window of the app runs the plugin with other rights.
    pub(crate) fn settle(&self, plugin: &Path, side: Side) -> Result<HomeLease, GatewayError> {
        let name = plugin.file_stem().unwrap_or_default().to_string_lossy();
        std::fs::create_dir_all(&self.folder).map_err(|error| disk_error(&self.folder, &error))?;
        let note = self.note(plugin);
        let lock_path = self.folder.join(format!("{name}.lock"));
        let lock = open_lock(&lock_path)?;
        let deadline = Instant::now() + self.wait;
        let mut has_tidied = false;
        loop {
            if is_taken(lock.try_lock_shared(), &lock_path)? {
                let home = note.read();
                if home.side == side && (!home.leftovers || has_tidied) {
                    return Ok(HomeLease(Mutex::new(Some(lock))));
                }
                unlock(&lock, &lock_path)?;
            }
            if is_taken(lock.try_lock(), &lock_path)? {
                let outcome = bring(&note, self.sides.as_ref(), plugin, side);
                unlock(&lock, &lock_path)?;
                outcome?;
                has_tidied = true;
                continue;
            }
            // Whoever holds it uses the data: where they are, or while bringing them over. Tidying can wait.
            has_tidied = true;
            if Instant::now() >= deadline {
                return Err(GatewayError::Unavailable(format!(
                    "{name} is running in another CloudStream window that has not noticed the change; close that window and try again"
                )));
            }
            thread::sleep(POLL);
        }
    }
}

fn open_lock(path: &Path) -> Result<File, GatewayError> {
    OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(path)
        .map_err(|error| disk_error(path, &error))
}

/// Whether the lock was taken; false when somebody else holds it.
fn is_taken(attempt: Result<(), TryLockError>, path: &Path) -> Result<bool, GatewayError> {
    match attempt {
        Ok(()) => Ok(true),
        Err(TryLockError::WouldBlock) => Ok(false),
        Err(TryLockError::Error(error)) => Err(disk_error(path, &error)),
    }
}

fn unlock(lock: &File, path: &Path) -> Result<(), GatewayError> {
    lock.unlock().map_err(|error| disk_error(path, &error))
}

fn disk_error(path: &Path, error: &std::io::Error) -> GatewayError {
    GatewayError::Unavailable(format!(
        "where the plugin's data lies cannot be kept in {}: {error}",
        path.display()
    ))
}

#[cfg(test)]
#[path = "plugin_homes_tests.rs"]
mod tests;
