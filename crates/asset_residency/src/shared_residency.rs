//! The cache shared between the UI thread and the threads that finish loads, and the RAII lease a
//! view holds while it is open.
//!
//! Lock order: `cache` before `pending_ends`. A lease dropped while its thread already holds the
//! cache (inside [`SharedResidency::with`]) cannot lock it again, so it leaves its end in
//! `pending_ends`; every `with` applies pending ends before and after its action, so no later
//! caller ever sees the ended lease, and its memory is freed at the latest by the next `with`.

use std::collections::HashMap;
use std::hash::Hash;
use std::sync::{Arc, Mutex, PoisonError, TryLockError};

use crate::residency_cache::{ResidencyCache, Weighed};

struct Shared<K, H, V> {
    cache: Mutex<ResidencyCache<K, H, V>>,
    /// Lease ends that could not take the cache lock, newest generation per holder (only the
    /// current generation of a holder can end it, so an older one is moot). Bounded by the number
    /// of holders.
    pending_ends: Mutex<HashMap<H, u64>>,
}

/// A [`ResidencyCache`] behind a lock, cheap to clone.
pub struct SharedResidency<K, H, V> {
    shared: Arc<Shared<K, H, V>>,
}

impl<K, H, V> Clone for SharedResidency<K, H, V> {
    fn clone(&self) -> Self {
        Self {
            shared: Arc::clone(&self.shared),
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
            shared: Arc::new(Shared {
                cache: Mutex::new(ResidencyCache::new(pool_budget_bytes)),
                pending_ends: Mutex::new(HashMap::new()),
            }),
        }
    }

    /// Runs `action` with the cache locked. Never call anything that waits (I/O, a loader, a UI
    /// callback) inside `action`.
    pub fn with<R>(&self, action: impl FnOnce(&mut ResidencyCache<K, H, V>) -> R) -> R {
        let mut cache = self
            .shared
            .cache
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        self.apply_pending_ends(&mut cache);
        let result = action(&mut cache);
        self.apply_pending_ends(&mut cache);
        result
    }

    /// Starts a lease on `holder`, replacing any earlier lease on it. The holder's set is let go
    /// when the lease is dropped.
    pub fn lease(&self, holder: H) -> ViewLeases<K, H, V> {
        let generation = self.with(|cache| cache.start_lease(holder.clone()));
        ViewLeases {
            store: self.clone(),
            holder,
            generation,
        }
    }

    fn end_lease(&self, holder: &H, generation: u64) {
        match self.shared.cache.try_lock() {
            Ok(mut cache) => {
                cache.end_lease(holder, generation);
            }
            Err(TryLockError::Poisoned(poisoned)) => {
                poisoned.into_inner().end_lease(holder, generation);
            }
            Err(TryLockError::WouldBlock) => self.defer_end(holder, generation),
        }
    }

    fn defer_end(&self, holder: &H, generation: u64) {
        let mut pending = self
            .shared
            .pending_ends
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let newest = pending.entry(holder.clone()).or_insert(generation);
        *newest = (*newest).max(generation);
    }

    fn apply_pending_ends(&self, cache: &mut ResidencyCache<K, H, V>) {
        let ends: Vec<(H, u64)> = self
            .shared
            .pending_ends
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .drain()
            .collect();
        for (holder, generation) in ends {
            cache.end_lease(&holder, generation);
        }
    }
}

/// A view's hold on the assets it shows, for as long as the view is open. Dropping it lets go of
/// all of them.
#[must_use = "dropping the lease at once lets go of everything it shows"]
pub struct ViewLeases<K, H, V>
where
    K: Eq + Hash + Clone,
    H: Eq + Hash + Clone,
    V: Clone + Weighed,
{
    store: SharedResidency<K, H, V>,
    holder: H,
    generation: u64,
}

impl<K, H, V> ViewLeases<K, H, V>
where
    K: Eq + Hash + Clone,
    H: Eq + Hash + Clone,
    V: Clone + Weighed,
{
    /// Sets the keys this view shows and returns those not in memory yet. Empty, changing nothing,
    /// once a newer lease on the same holder replaced this one.
    pub fn reconcile(&self, keys: impl IntoIterator<Item = K>) -> Vec<K> {
        self.store
            .with(|cache| cache.reconcile_leased(self.holder.clone(), self.generation, keys))
            .unwrap_or_default()
    }

    /// The holder this lease is on.
    pub fn holder(&self) -> &H {
        &self.holder
    }
}

impl<K, H, V> Drop for ViewLeases<K, H, V>
where
    K: Eq + Hash + Clone,
    H: Eq + Hash + Clone,
    V: Clone + Weighed,
{
    fn drop(&mut self) {
        self.store.end_lease(&self.holder, self.generation);
    }
}

#[cfg(test)]
#[path = "shared_residency_tests.rs"]
mod tests;
