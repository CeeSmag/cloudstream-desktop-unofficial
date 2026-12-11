//! Decoded assets shared by every view that shows them.
//!
//! Memory rule: an asset stays while at least one holder (a view: a list, a band, a page) lists it
//! among the keys it shows. An asset no holder lists goes to the recently-used pool, which keeps at
//! most `pool_budget_bytes`, least recently used out first. Held assets are never evicted, so what
//! the viewer sees never vanishes; a pool of 0 frees an asset the moment its last holder lets go.
//!
//! A holder can also be leased ([`ResidencyCache::start_lease`]): every lease gets a generation,
//! and only the current one may change or end the holder's set, so a late release of an older
//! lease can never wipe a newer one.

use std::collections::{HashMap, HashSet};
use std::hash::Hash;

/// Most assets kept at once, held and pooled together. Views hold far fewer (a screenful plus
/// margins); this only bounds a runaway caller.
pub const MAX_ENTRIES: usize = 4096;

/// The memory an asset takes.
pub trait Weighed {
    /// Bytes this asset holds in memory.
    fn weight_bytes(&self) -> usize;
}

struct Entry<V> {
    value: V,
    bytes: usize,
    last_used: u64,
}

/// The assets in memory, who holds them, and the pool of those nobody holds.
pub struct ResidencyCache<K, H, V> {
    pool_budget_bytes: usize,
    stored_bytes: usize,
    held_bytes: usize,
    clock: u64,
    next_generation: u64,
    entries: HashMap<K, Entry<V>>,
    holders: HashMap<H, HashSet<K>>,
    holder_counts: HashMap<K, usize>,
    generations: HashMap<H, u64>,
}

impl<K, H, V> ResidencyCache<K, H, V>
where
    K: Eq + Hash + Clone,
    H: Eq + Hash + Clone,
    V: Clone + Weighed,
{
    /// An empty cache whose pool keeps at most `pool_budget_bytes` of unheld assets.
    pub fn new(pool_budget_bytes: usize) -> Self {
        Self {
            pool_budget_bytes,
            stored_bytes: 0,
            held_bytes: 0,
            clock: 0,
            next_generation: 0,
            entries: HashMap::new(),
            holders: HashMap::new(),
            holder_counts: HashMap::new(),
            generations: HashMap::new(),
        }
    }

    /// Sets the keys `holder` shows, replacing its previous set, and returns those of them not in
    /// memory yet (to load). Keys it no longer shows go to the pool.
    pub fn reconcile(&mut self, holder: H, keys: impl IntoIterator<Item = K>) -> Vec<K> {
        let wanted: HashSet<K> = keys.into_iter().collect();
        let previous = self.holders.remove(&holder).unwrap_or_default();
        for key in wanted.difference(&previous) {
            self.add_holder_of(key);
        }
        for key in previous.difference(&wanted) {
            self.remove_holder_of(key);
        }
        let missing = wanted
            .iter()
            .filter(|key| !self.entries.contains_key(*key))
            .cloned()
            .collect();
        if !wanted.is_empty() {
            self.holders.insert(holder, wanted);
        }
        self.trim_pool();
        missing
    }

    /// Lets go of everything `holder` shows.
    pub fn release_holder(&mut self, holder: &H) {
        if let Some(previous) = self.holders.remove(holder) {
            for key in &previous {
                self.remove_holder_of(key);
            }
        }
        self.trim_pool();
    }

    /// Lets go of what every holder shows (current leases stay current, with nothing held).
    pub fn release_all_holders(&mut self) {
        let holders: Vec<H> = self.holders.keys().cloned().collect();
        for holder in &holders {
            self.release_holder(holder);
        }
    }

    /// Frees every pooled asset now, whatever the pool's budget; held ones stay. Returns how many
    /// were freed.
    pub fn evict_pool(&mut self) -> usize {
        let mut freed = 0;
        while self.evict_least_recently_pooled() {
            freed += 1;
        }
        if self.entries.is_empty() {
            self.entries.shrink_to_fit();
        }
        freed
    }

    /// Starts a new lease on `holder`: whatever it held is let go, and older leases lose the right
    /// to change it. Returns the lease's generation.
    pub fn start_lease(&mut self, holder: H) -> u64 {
        self.next_generation = self.next_generation.saturating_add(1);
        let generation = self.next_generation;
        self.release_holder(&holder);
        self.generations.insert(holder, generation);
        generation
    }

    /// [`ResidencyCache::reconcile`] for the lease `generation` of `holder`; `None` (and nothing
    /// changed) when a newer lease replaced it or it ended.
    pub fn reconcile_leased(
        &mut self,
        holder: H,
        generation: u64,
        keys: impl IntoIterator<Item = K>,
    ) -> Option<Vec<K>> {
        if self.generations.get(&holder) != Some(&generation) {
            return None;
        }
        Some(self.reconcile(holder, keys))
    }

    /// Ends the lease `generation` of `holder`, letting go of what it shows. Returns whether it was
    /// the current lease (a stale one changes nothing).
    pub fn end_lease(&mut self, holder: &H, generation: u64) -> bool {
        if self.generations.get(holder) != Some(&generation) {
            return false;
        }
        self.generations.remove(holder);
        self.release_holder(holder);
        true
    }

    /// The asset under `key`, marked as just used.
    pub fn get(&mut self, key: &K) -> Option<V> {
        self.clock = self.clock.saturating_add(1);
        let now = self.clock;
        self.entries.get_mut(key).map(|entry| {
            entry.last_used = now;
            entry.value.clone()
        })
    }

    /// Files a loaded asset. Returns the value every view of `key` shares (the one already stored,
    /// else `value`), or `None` when no holder wants `key` any more: a load that finished after
    /// its view moved on is dropped, never stored. When [`MAX_ENTRIES`] are held, `value` is
    /// returned for showing without being kept.
    pub fn insert(&mut self, key: K, value: V) -> Option<V> {
        if !self.is_held(&key) {
            return None;
        }
        if let Some(stored) = self.get(&key) {
            return Some(stored);
        }
        if self.entries.len() >= MAX_ENTRIES && !self.evict_least_recently_pooled() {
            return Some(value);
        }
        let bytes = value.weight_bytes();
        self.entries.insert(
            key,
            Entry {
                value: value.clone(),
                bytes,
                last_used: self.clock,
            },
        );
        self.stored_bytes = self.stored_bytes.saturating_add(bytes);
        self.held_bytes = self.held_bytes.saturating_add(bytes);
        Some(value)
    }

    /// Changes the pool's size; a smaller pool frees at once.
    pub fn set_pool_budget(&mut self, bytes: usize) {
        self.pool_budget_bytes = bytes;
        self.trim_pool();
    }

    /// Whether any holder shows `key`.
    pub fn is_held(&self, key: &K) -> bool {
        self.holder_counts.contains_key(key)
    }

    /// Whether `holder` shows `key`.
    pub fn is_held_by(&self, holder: &H, key: &K) -> bool {
        self.holders
            .get(holder)
            .is_some_and(|keys| keys.contains(key))
    }

    /// How many keys `holder` shows.
    pub fn held_count(&self, holder: &H) -> usize {
        self.holders.get(holder).map_or(0, HashSet::len)
    }

    /// Assets in memory, held and pooled.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether nothing is in memory.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Bytes of every asset in memory.
    pub fn stored_bytes(&self) -> usize {
        self.stored_bytes
    }

    /// Bytes of the assets some holder shows.
    pub fn held_bytes(&self) -> usize {
        self.held_bytes
    }

    /// Bytes of the assets in the pool (nobody shows them).
    pub fn pooled_bytes(&self) -> usize {
        self.stored_bytes.saturating_sub(self.held_bytes)
    }

    /// The pool's size.
    pub fn pool_budget_bytes(&self) -> usize {
        self.pool_budget_bytes
    }

    fn add_holder_of(&mut self, key: &K) {
        let count = self.holder_counts.entry(key.clone()).or_insert(0);
        *count = count.saturating_add(1);
        if *count == 1 {
            let bytes = self.entries.get(key).map_or(0, |entry| entry.bytes);
            self.held_bytes = self.held_bytes.saturating_add(bytes);
        }
    }

    fn remove_holder_of(&mut self, key: &K) {
        let Some(count) = self.holder_counts.get_mut(key) else {
            return;
        };
        *count = count.saturating_sub(1);
        if *count > 0 {
            return;
        }
        self.holder_counts.remove(key);
        let bytes = self.entries.get(key).map_or(0, |entry| entry.bytes);
        self.held_bytes = self.held_bytes.saturating_sub(bytes);
    }

    fn trim_pool(&mut self) {
        while self.pooled_bytes() > self.pool_budget_bytes {
            if !self.evict_least_recently_pooled() {
                return;
            }
        }
        if self.entries.is_empty() {
            self.entries.shrink_to_fit();
        }
    }

    fn evict_least_recently_pooled(&mut self) -> bool {
        let victim = self
            .entries
            .iter()
            .filter(|(key, _)| !self.holder_counts.contains_key(*key))
            .min_by_key(|(_, entry)| entry.last_used)
            .map(|(key, _)| key.clone());
        let Some(entry) = victim.and_then(|key| self.entries.remove(&key)) else {
            return false;
        };
        self.stored_bytes = self.stored_bytes.saturating_sub(entry.bytes);
        true
    }

    /// Recomputes every byte count and holder count from scratch: what the running totals must
    /// equal. Tests call it after every step.
    #[cfg(test)]
    pub(crate) fn check_invariants(&self) {
        let stored: usize = self.entries.values().map(|entry| entry.bytes).sum();
        let held: usize = self
            .entries
            .iter()
            .filter(|(key, _)| self.holder_counts.contains_key(*key))
            .map(|(_, entry)| entry.bytes)
            .sum();
        assert_eq!(self.stored_bytes, stored, "stored bytes drifted");
        assert_eq!(self.held_bytes, held, "held bytes drifted");
        assert!(
            self.pooled_bytes() <= self.pool_budget_bytes,
            "pool over budget"
        );
        let mut counts: HashMap<&K, usize> = HashMap::new();
        for keys in self.holders.values() {
            assert!(!keys.is_empty(), "an empty holder set is kept");
            for key in keys {
                *counts.entry(key).or_insert(0) += 1;
            }
        }
        assert_eq!(
            counts.len(),
            self.holder_counts.len(),
            "holder counts drifted"
        );
        for (key, count) in counts {
            assert_eq!(
                self.holder_counts.get(key),
                Some(&count),
                "holder count drifted"
            );
        }
    }
}

#[cfg(test)]
#[path = "residency_cache_tests.rs"]
mod tests;
