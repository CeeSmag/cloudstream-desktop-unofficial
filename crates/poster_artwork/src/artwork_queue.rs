//! Scoped request queue and in-flight waiter table for [`crate::ArtworkLoader`].
//!
//! Each queued or in-flight download carries a monotonic `job_id` so cancelling a scope and
//! immediately re-requesting the same URL under a new scope can never cross-deliver or drop
//! the newer request's waiters.

use std::collections::{HashMap, HashSet};

use crate::artwork_ephemeral_cache::DiskCacheTier;
use crate::{ArtworkCallback, ArtworkHeaders, ArtworkSize};

/// Reclaim backing storage of the queue/waiter table once completely empty past this capacity.
const SHRINK_CAPACITY_THRESHOLD: usize = 64;

/// Opaque caller-owned handle grouping related artwork requests (such as one open screen) so
/// leaving or replacing that screen can cancel only its own queued and in-flight downloads.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ArtworkScope(pub(crate) u64);

impl ArtworkScope {
    /// Numeric identifier for structured logs.
    pub fn id(self) -> u64 {
        self.0
    }
}

pub(crate) struct Job {
    pub(crate) id: u64,
    pub(crate) url: String,
    /// What the answer is filed under (the address, plus the size when it is a tile).
    pub(crate) key: String,
    pub(crate) size: ArtworkSize,
    pub(crate) headers: ArtworkHeaders,
    /// Which disk cache tier this job reads from and writes to.
    pub(crate) disk_tier: DiskCacheTier,
    /// Ephemeral session epoch captured at enqueue time (used when `disk_tier == Ephemeral`).
    pub(crate) ephemeral_epoch: Option<u64>,
}

pub(crate) struct Waiter {
    pub(crate) scope: Option<ArtworkScope>,
    pub(crate) cache_in_memory: bool,
    pub(crate) on_done: ArtworkCallback,
}

pub(crate) struct WaitingEntry {
    pub(crate) job_id: u64,
    pub(crate) waiters: Vec<Waiter>,
}

pub(crate) struct QueueState {
    /// Waiting downloads, newest last (served first).
    pub(crate) jobs: Vec<Job>,
    /// Everyone waiting for an address that is queued or loading.
    pub(crate) waiting: HashMap<String, WaitingEntry>,
    next_job_id: u64,
    pub(crate) closed: bool,
}

impl QueueState {
    pub(crate) fn new() -> Self {
        Self {
            jobs: Vec::new(),
            waiting: HashMap::new(),
            next_job_id: 0,
            closed: false,
        }
    }

    /// True while `job_id` is still the active job for `key` with at least one waiter.
    pub(crate) fn is_job_live(&self, key: &str, job_id: u64) -> bool {
        self.waiting
            .get(key)
            .is_some_and(|entry| entry.job_id == job_id && !entry.waiters.is_empty())
    }

    /// Attaches `waiter` to an already-queued or in-flight request for `key`, if one exists.
    pub(crate) fn coalesce_waiter(
        &mut self,
        key: &str,
        waiter: Waiter,
        disk_tier: DiskCacheTier,
    ) -> Result<(), Waiter> {
        let Some(entry) = self.waiting.get_mut(key) else {
            return Err(waiter);
        };
        entry.waiters.push(waiter);
        if let Some(job) = self.jobs.iter_mut().rev().find(|job| job.key == key) {
            job.disk_tier = job.disk_tier.merge(disk_tier);
        }
        Ok(())
    }

    /// Enqueues a new download job and registers its first waiter.
    pub(crate) fn queue_job(&mut self, mut job: Job, waiter: Waiter) {
        self.next_job_id += 1;
        job.id = self.next_job_id;
        self.waiting.insert(
            job.key.clone(),
            WaitingEntry {
                job_id: job.id,
                waiters: vec![waiter],
            },
        );
        self.jobs.push(job);
    }

    /// Cancels every queued job that no worker has started yet, leaving in-flight jobs untouched.
    pub(crate) fn cancel_all_pending(&mut self) -> Vec<ArtworkCallback> {
        let jobs = std::mem::take(&mut self.jobs);
        let mut callbacks = Vec::new();
        for job in jobs {
            if let Some(entry) = self.waiting.remove(&job.key) {
                callbacks.extend(entry.waiters.into_iter().map(|waiter| waiter.on_done));
            }
        }
        self.maybe_shrink();
        callbacks
    }

    /// Cancels every queued or in-flight waiter tagged with `scope`, dropping any queued job whose
    /// waiter list becomes empty while leaving other scopes' waiters intact.
    pub(crate) fn cancel_scope(&mut self, scope: ArtworkScope) -> Vec<ArtworkCallback> {
        let mut callbacks = Vec::new();
        let mut abandoned = HashSet::new();
        for (key, entry) in &mut self.waiting {
            extract_scope_waiters(&mut entry.waiters, scope, &mut callbacks);
            if entry.waiters.is_empty() {
                abandoned.insert(key.clone());
            }
        }
        if !abandoned.is_empty() {
            for key in &abandoned {
                self.waiting.remove(key);
            }
            self.jobs.retain(|job| !abandoned.contains(&job.key));
            self.maybe_shrink();
        }
        callbacks
    }

    /// Removes and returns the waiters for `key` if `job_id` is still the active job.
    pub(crate) fn take_finished(
        &mut self,
        key: &str,
        job_id: u64,
    ) -> Option<(Vec<ArtworkCallback>, bool)> {
        if !self
            .waiting
            .get(key)
            .is_some_and(|entry| entry.job_id == job_id)
        {
            return None;
        }
        let entry = self.waiting.remove(key)?;
        let should_cache = entry.waiters.iter().any(|waiter| waiter.cache_in_memory);
        let callbacks = entry
            .waiters
            .into_iter()
            .map(|waiter| waiter.on_done)
            .collect();
        self.maybe_shrink();
        Some((callbacks, should_cache))
    }

    /// Closes the queue and extracts every remaining waiting callback.
    pub(crate) fn close_and_drain(&mut self) -> Vec<ArtworkCallback> {
        self.closed = true;
        self.jobs.clear();
        let waiting = std::mem::take(&mut self.waiting);
        self.maybe_shrink();
        waiting
            .into_values()
            .flat_map(|entry| entry.waiters.into_iter().map(|waiter| waiter.on_done))
            .collect()
    }

    #[cfg(test)]
    pub(crate) fn pending_counts(&self) -> (usize, usize) {
        (self.jobs.len(), self.waiting.len())
    }

    fn maybe_shrink(&mut self) {
        if self.jobs.is_empty() && self.jobs.capacity() > SHRINK_CAPACITY_THRESHOLD {
            self.jobs.shrink_to_fit();
        }
        if self.waiting.is_empty() && self.waiting.capacity() > SHRINK_CAPACITY_THRESHOLD {
            self.waiting.shrink_to_fit();
        }
    }
}

fn extract_scope_waiters(
    waiters: &mut Vec<Waiter>,
    scope: ArtworkScope,
    cancelled: &mut Vec<ArtworkCallback>,
) {
    let mut kept = Vec::with_capacity(waiters.len());
    for waiter in waiters.drain(..) {
        if waiter.scope == Some(scope) {
            cancelled.push(waiter.on_done);
        } else {
            kept.push(waiter);
        }
    }
    *waiters = kept;
}
