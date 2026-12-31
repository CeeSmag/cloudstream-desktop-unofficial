//! The plugin lists read so far, shared by everything that shows, installs or updates plugins.
//!
//! Lists are read on several threads at once, each for as long as the network takes, and never
//! under the lock here. Numbers that only grow say in which order things happened, so that a
//! reading that comes in late never takes the place of a newer one: neither of a later reading of
//! the same repository, nor of the set of repositories the viewer has changed since.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use crate::plugin_index::{IndexedRepository, PluginIndex};

/// The newest plugin lists (`docs/PLUGIN_UPDATES.md`).
#[derive(Debug, Default)]
pub(crate) struct PluginCatalog {
    kept: Mutex<Kept>,
}

#[derive(Debug, Default)]
struct Kept {
    /// Every repository's plugins; `None` until all were read, and after the set changed.
    index: Option<Arc<PluginIndex>>,
    /// The number given out last.
    last_number: u64,
    /// The number at the last change other than a reading of everything.
    changed_at: u64,
}

impl Kept {
    fn next_number(&mut self) -> u64 {
        self.last_number += 1;
        self.last_number
    }

    /// A reading of everything that is under way now is out of date.
    fn note_change(&mut self) {
        self.changed_at = self.next_number();
    }
}

impl PluginCatalog {
    /// Everything read, if it was.
    pub(crate) fn index(&self) -> Option<Arc<PluginIndex>> {
        self.lock().index.clone()
    }

    /// The number of this moment: higher than every one given out before.
    pub(crate) fn next_number(&self) -> u64 {
        self.lock().next_number()
    }

    /// The set of repositories changed: everything is read again when it is next needed.
    pub(crate) fn forget(&self) {
        let mut kept = self.lock();
        kept.index = None;
        kept.note_change();
    }

    /// Keeps a reading of every repository that began as number `began`, unless something changed
    /// since. Returns whether it was kept.
    pub(crate) fn keep_all(&self, began: u64, index: Arc<PluginIndex>) -> bool {
        let mut kept = self.lock();
        if kept.changed_at > began {
            return false;
        }
        kept.index = Some(index);
        true
    }

    /// Puts `fresh` in place of the same repository's earlier reading; the others stay.
    pub(crate) fn keep_one(&self, fresh: &IndexedRepository) {
        let mut kept = self.lock();
        kept.note_change();
        let newer = kept
            .index
            .as_ref()
            .and_then(|index| index.with_reading(fresh));
        if let Some(newer) = newer {
            kept.index = Some(Arc::new(newer));
        }
    }

    fn lock(&self) -> MutexGuard<'_, Kept> {
        self.kept.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[cfg(test)]
#[path = "plugin_catalog_tests.rs"]
mod tests;
