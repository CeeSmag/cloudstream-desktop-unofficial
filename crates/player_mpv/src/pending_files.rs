//! Files waiting for the stream they belong to to finish loading (subtitles, separate audio).
//!
//! Each batch is tagged with the stream generation it was queued for, so files of a stream that
//! was replaced meanwhile are never handed to the stream that replaced it.

/// The waiting files and the stream generation they belong to.
#[derive(Debug)]
pub(crate) struct PendingFiles<T> {
    generation: u64,
    files: Vec<T>,
}

impl<T> Default for PendingFiles<T> {
    fn default() -> Self {
        Self {
            generation: 0,
            files: Vec::new(),
        }
    }
}

impl<T: Clone> PendingFiles<T> {
    /// A new stream started: forgets what was waiting and queues `files` for `generation`.
    pub(crate) fn replace(&mut self, generation: u64, files: Vec<T>) {
        self.generation = generation;
        self.files = files;
    }

    /// Queues more files for the stream that is current.
    pub(crate) fn extend(&mut self, files: &[T]) {
        self.files.extend_from_slice(files);
    }

    /// How many files wait for any stream.
    pub(crate) fn len(&self) -> usize {
        self.files.len()
    }

    /// How many files wait for stream `generation`.
    pub(crate) fn len_for(&self, generation: u64) -> usize {
        if self.generation == generation {
            self.files.len()
        } else {
            0
        }
    }

    /// Hands over the waiting files when they belong to stream `generation`; files queued for
    /// another stream stay where they are (and are never handed to this one).
    pub(crate) fn take_for(&mut self, generation: u64) -> Vec<T> {
        if self.generation == generation {
            std::mem::take(&mut self.files)
        } else {
            Vec::new()
        }
    }
}
