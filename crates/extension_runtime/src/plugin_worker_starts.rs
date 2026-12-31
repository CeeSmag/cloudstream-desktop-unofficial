//! Starting a parked plugin on first use: at most one start per plugin, several plugins side by
//! side up to the resident limit, and an uninstall or update always wins over a start.
//!
//! A start is entered in [`PluginStarts`] before the process exists and leaves it when the start
//! ends (a guard, so a panic ends it too). Whoever changes the plugin's file cancels the entry,
//! ends the process that was starting and waits until the entry is gone: the old plugin can then
//! neither come back nor keep its file open (Windows refuses to replace an open file).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::{Arc, PoisonError};

use core_model::ProviderInfo;
use extension_api::GatewayError;

use crate::plugin_worker_maps::{PluginRecord, Worker};
use crate::plugin_worker_pool::PluginWorkerPool;

/// The starts in progress, by plugin file.
#[derive(Default)]
pub(crate) struct PluginStarts {
    in_progress: HashMap<PathBuf, Start>,
}

#[derive(Default)]
struct Start {
    /// The process being started, once it was spawned.
    worker: Option<Worker>,
    /// The plugin was unloaded, replaced or uninstalled meanwhile: the result is thrown away.
    cancelled: bool,
}

impl PluginStarts {
    /// Whether `path` may start now: nobody else starts it, and fewer than `limit` others start.
    fn has_room_for(&self, path: &Path, limit: Option<usize>) -> bool {
        !self.in_progress.contains_key(path)
            && limit.is_none_or(|limit| self.in_progress.len() < limit)
    }

    fn begin(&mut self, path: &Path) {
        self.in_progress
            .insert(path.to_path_buf(), Start::default());
    }

    /// Notes the spawned process; false when the start was cancelled before it existed.
    fn attach(&mut self, path: &Path, worker: &Worker) -> bool {
        match self.in_progress.get_mut(path) {
            Some(start) if !start.cancelled => {
                start.worker = Some(Arc::clone(worker));
                true
            }
            _ => false,
        }
    }

    fn is_cancelled(&self, path: &Path) -> bool {
        self.in_progress
            .get(path)
            .is_none_or(|start| start.cancelled)
    }

    /// The process became the plugin's live worker: cancelling no longer ends it here.
    fn hand_over(&mut self, path: &Path) {
        if let Some(start) = self.in_progress.get_mut(path) {
            start.worker = None;
        }
    }

    fn end(&mut self, path: &Path) {
        self.in_progress.remove(path);
    }

    /// Cancels the start of `path`, handing back its process to be ended.
    pub(crate) fn cancel(&mut self, path: &Path) -> Option<Worker> {
        let start = self.in_progress.get_mut(path)?;
        start.cancelled = true;
        start.worker.take()
    }

    /// Cancels every start (the app is closing).
    pub(crate) fn cancel_all(&mut self) -> Vec<Worker> {
        self.in_progress
            .values_mut()
            .filter_map(|start| {
                start.cancelled = true;
                start.worker.take()
            })
            .collect()
    }

    fn is_starting(&self, path: &Path) -> bool {
        self.in_progress.contains_key(path)
    }
}

/// One start in progress; dropping it ends the entry and wakes everyone waiting for it.
struct StartEntry<'a> {
    pool: &'a PluginWorkerPool,
    path: &'a Path,
}

impl Drop for StartEntry<'_> {
    fn drop(&mut self) {
        self.pool.lock_maps().starts.end(self.path);
        self.pool.start_ended.notify_all();
    }
}

impl PluginWorkerPool {
    /// Starts the parked plugin at `path`. Returns its worker, already counted as in use by this
    /// caller, or `None` when another thread had started it first.
    pub(crate) fn revive_path(&self, path: &Path) -> Result<Option<Worker>, GatewayError> {
        let Some((record, _entry)) = self.enter_start(path)? else {
            return Ok(None);
        };
        tracing::info!(path = %path.display(), trusted = record.trusted, "starting plugin worker on first use");
        self.make_room();
        let worker = (self.start)(path, record.trusted)?;
        if !self.lock_maps().starts.attach(path, &worker) {
            worker.shutdown();
            return Err(changed_meanwhile(path));
        }
        if self.debug_logging.load(Ordering::SeqCst) {
            let _ = worker.set_debug_logging(true);
        }
        match worker.load_extension(path, record.trusted) {
            Ok(providers) => self.finish_start(path, worker, record, providers),
            Err(error) => {
                worker.shutdown();
                Err(error)
            }
        }
    }

    /// Waits for its turn and enters the start of `path`; `None` when it runs already.
    fn enter_start<'a>(
        &'a self,
        path: &'a Path,
    ) -> Result<Option<(PluginRecord, StartEntry<'a>)>, GatewayError> {
        let mut maps = self.lock_maps();
        loop {
            if maps.by_path_contains(path) {
                return Ok(None);
            }
            let Some(record) = maps.record(path).cloned() else {
                return Err(GatewayError::Unavailable(format!(
                    "no record to start the plugin at {}",
                    path.display()
                )));
            };
            if maps.starts.has_room_for(path, self.limit()) {
                maps.starts.begin(path);
                drop(maps);
                return Ok(Some((record, StartEntry { pool: self, path })));
            }
            // Every start ends: loading has a time limit, and its entry goes with its guard.
            maps = self
                .start_ended
                .wait(maps)
                .unwrap_or_else(PoisonError::into_inner);
        }
    }

    /// Makes the started worker the plugin's live one, unless the plugin changed meanwhile.
    fn finish_start(
        &self,
        path: &Path,
        worker: Worker,
        record: PluginRecord,
        providers: Vec<ProviderInfo>,
    ) -> Result<Option<Worker>, GatewayError> {
        let is_current = {
            let mut maps = self.lock_maps();
            let is_current = !maps.starts.is_cancelled(path);
            if is_current {
                // The original provider routes stay: a started plugin cannot take another's name.
                maps.insert_leased(path.to_path_buf(), Arc::clone(&worker), record);
                maps.report_providers(path, providers);
                maps.starts.hand_over(path);
            }
            is_current
        };
        if !is_current {
            worker.shutdown();
            return Err(changed_meanwhile(path));
        }
        self.enforce_resident_limit(path);
        Ok(Some(worker))
    }

    /// Forgets the plugin at `path`: cancels a start in progress and waits for its end, so nothing
    /// of it runs or holds its file afterwards. Returns the live worker, still running.
    pub(crate) fn take_out(&self, path: &Path) -> Option<Worker> {
        let (live, starting) = {
            let mut maps = self.lock_maps();
            (maps.remove(path), maps.starts.cancel(path))
        };
        if let Some(worker) = starting {
            tracing::info!(path = %path.display(), "the plugin changed while it was starting; ending that start");
            worker.shutdown();
        }
        let mut maps = self.lock_maps();
        while maps.starts.is_starting(path) {
            maps = self
                .start_ended
                .wait(maps)
                .unwrap_or_else(PoisonError::into_inner);
        }
        live
    }
}

fn changed_meanwhile(path: &Path) -> GatewayError {
    GatewayError::Unavailable(format!(
        "the plugin at {} was changed or removed while it was starting",
        path.display()
    ))
}

#[cfg(test)]
#[path = "plugin_worker_starts_tests.rs"]
mod tests;
