//! The cache shared between the UI thread and the threads that finish loads: one lock, held only
//! for one action at a time.

use std::hash::Hash;
use std::sync::{Arc, Mutex, PoisonError};

use crate::residency_cache::{ResidencyCache, Weighed};

/// A [`ResidencyCache`] behind a lock, cheap to clone.
pub struct SharedResidency<K, H, V> {
    cache: Arc<Mutex<ResidencyCache<K, H, V>>>,
}

impl<K, H, V> Clone for SharedResidency<K, H, V> {
    fn clone(&self) -> Self {
        Self {
            cache: Arc::clone(&self.cache),
        }
    }
}

impl<K, H, V> SharedResidency<K, H, V>
where
    K: Eq + Hash + Clone,
    H: Eq + Hash + Clone,
    V: Clone + Weighed,
{
    /// An empty shared cache whose pool keeps at most `pool_budget_bytes`.
    pub fn new(pool_budget_bytes: usize) -> Self {
        Self {
            cache: Arc::new(Mutex::new(ResidencyCache::new(pool_budget_bytes))),
        }
    }

    /// Runs `action` with the cache locked. Never call anything that waits (I/O, a loader, a UI
    /// callback) inside `action`.
    pub fn with<R>(&self, action: impl FnOnce(&mut ResidencyCache<K, H, V>) -> R) -> R {
        let mut cache = self.cache.lock().unwrap_or_else(PoisonError::into_inner);
        action(&mut cache)
    }
}

#[cfg(test)]
#[path = "shared_residency_tests.rs"]
mod tests;
