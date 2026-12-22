//! Writes the watch position on a thread of its own. Every write waits for the disk (the database
//! syncs each statement), and the thread that asked used to be the one that draws the video.
//!
//! Guarantees: updates are written in the order they were handed in, only the newest one of an
//! episode is kept while the disk is busy, and [`ProgressWriter::flush`] returns once everything
//! handed in before it is written (or a bounded wait ran out).

use std::collections::VecDeque;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use core_model::WatchProgress;
use storage::{ResumeStore, WatchProgressStore};

use crate::playback_resume::ResumeChange;
use crate::ServiceError;

/// Episodes waiting for the disk. More than one only while the disk stalls and the viewer moves on.
const MAX_WAITING: usize = 16;
/// How long [`ProgressWriter::flush`] waits for a disk that does not answer.
const FLUSH_LIMIT: Duration = Duration::from_secs(3);

/// One save: how far an episode was watched, and what that means for its show.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct ProgressUpdate {
    pub(crate) progress: WatchProgress,
    pub(crate) resume: ResumeChange,
}

/// Where updates end up. A trait so the ordering is tested without a disk.
pub(crate) trait ProgressSink: Send + Sync {
    /// Writes one update.
    fn write(&self, update: &ProgressUpdate) -> Result<(), ServiceError>;
}

/// The app's database.
pub(crate) struct StoreSink {
    pub(crate) progress: WatchProgressStore,
    pub(crate) resume: ResumeStore,
}

impl ProgressSink for StoreSink {
    fn write(&self, update: &ProgressUpdate) -> Result<(), ServiceError> {
        self.progress.save(&update.progress)?;
        match &update.resume {
            ResumeChange::Nothing => {}
            ResumeChange::Save(pointer) => self.resume.save(pointer)?,
            ResumeChange::Remove => {
                let _ = self
                    .resume
                    .remove(&update.progress.provider, &update.progress.detail_url)?;
            }
        }
        Ok(())
    }
}

/// Hands updates to the writing thread. Dropping it writes what is still waiting.
pub(crate) struct ProgressWriter {
    shared: Arc<Shared>,
    /// `None` when the thread could not start: updates are then written by the caller.
    worker: Option<JoinHandle<()>>,
}

struct Shared {
    sink: Box<dyn ProgressSink>,
    queue: Mutex<Queue>,
    changed: Condvar,
}

#[derive(Default)]
struct Queue {
    waiting: VecDeque<ProgressUpdate>,
    /// An update left the queue but is not on the disk yet.
    is_writing: bool,
    closing: bool,
}

impl ProgressWriter {
    pub(crate) fn start(sink: Box<dyn ProgressSink>) -> Self {
        let shared = Arc::new(Shared {
            sink,
            queue: Mutex::default(),
            changed: Condvar::new(),
        });
        let for_worker = Arc::clone(&shared);
        let worker = thread::Builder::new()
            .name("watch-progress".into())
            .spawn(move || for_worker.write_until_closed())
            .inspect_err(|error| {
                tracing::warn!(%error, "no thread for the watch position: it is saved directly");
            })
            .ok();
        Self { shared, worker }
    }

    /// Hands an update over; the disk is not waited for.
    pub(crate) fn submit(&self, update: ProgressUpdate) {
        if self.worker.is_none() {
            self.shared.write(&update);
            return;
        }
        self.shared.lock().add(update);
        self.shared.changed.notify_all();
    }

    /// Waits until everything handed in so far is written. Returns at once when nothing waits.
    pub(crate) fn flush(&self) {
        let queue = self.shared.lock();
        let (_queue, waited) = self
            .shared
            .changed
            .wait_timeout_while(queue, FLUSH_LIMIT, |queue| !queue.is_idle())
            .unwrap_or_else(PoisonError::into_inner);
        if waited.timed_out() {
            tracing::warn!("the disk did not take the watch position in time");
        }
    }
}

impl Drop for ProgressWriter {
    fn drop(&mut self) {
        self.shared.lock().closing = true;
        self.shared.changed.notify_all();
        if let Some(worker) = self.worker.take() {
            if worker.join().is_err() {
                tracing::error!("the watch position thread panicked");
            }
        }
    }
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, Queue> {
        self.queue.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn write_until_closed(&self) {
        while let Some(update) = self.next() {
            // The queue is not locked here: a slow disk never holds up whoever hands in the next.
            self.write(&update);
            self.lock().is_writing = false;
            self.changed.notify_all();
        }
    }

    /// The next update to write; `None` once the writer closes and nothing is left.
    fn next(&self) -> Option<ProgressUpdate> {
        let mut queue = self
            .changed
            .wait_while(self.lock(), |queue| {
                queue.waiting.is_empty() && !queue.closing
            })
            .unwrap_or_else(PoisonError::into_inner);
        let update = queue.waiting.pop_front();
        queue.is_writing = update.is_some();
        update
    }

    fn write(&self, update: &ProgressUpdate) {
        if let Err(error) = self.sink.write(update) {
            tracing::warn!(%error, "could not save watch progress");
        }
    }
}

impl Queue {
    fn is_idle(&self) -> bool {
        self.waiting.is_empty() && !self.is_writing
    }

    /// Adds an update behind the others, in place of an older one of the same episode.
    fn add(&mut self, update: ProgressUpdate) {
        self.waiting
            .retain(|waiting| !waiting.is_same_episode(&update));
        if self.waiting.len() >= MAX_WAITING {
            tracing::warn!("the disk is not taking watch positions: the oldest one is dropped");
            self.waiting.pop_front();
        }
        self.waiting.push_back(update);
    }
}

impl ProgressUpdate {
    fn is_same_episode(&self, other: &Self) -> bool {
        self.progress.provider == other.progress.provider
            && self.progress.media_key == other.progress.media_key
    }
}

#[cfg(test)]
#[path = "progress_writer_tests.rs"]
mod tests;
