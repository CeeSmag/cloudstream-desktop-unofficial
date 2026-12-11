use std::sync::mpsc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use super::SharedResidency;
use crate::residency_cache::Weighed;

#[derive(Debug, Clone, PartialEq, Eq)]
struct Asset(usize);

impl Weighed for Asset {
    fn weight_bytes(&self) -> usize {
        self.0
    }
}

type Store = SharedResidency<u32, u32, Asset>;

/// A deadlock fails the test instead of hanging it.
const JOIN_DEADLINE: Duration = Duration::from_secs(10);
const THREADS: u32 = 8;
const ROUNDS: u32 = 600;
const KEYS: u32 = 24;
/// A holder every thread leases, so leases replace each other across threads.
const SHARED_HOLDER: u32 = 1_000;

/// Joins every thread, failing on a panic or when they are not done by the deadline.
fn join_all(handles: Vec<JoinHandle<()>>) {
    let deadline = Instant::now() + JOIN_DEADLINE;
    for handle in handles {
        while !handle.is_finished() {
            assert!(Instant::now() < deadline, "threads deadlocked");
            thread::yield_now();
        }
        handle.join().expect("a thread panicked");
    }
}

/// A small deterministic random sequence (xorshift), one per thread.
struct Steps(u64);

impl Steps {
    fn next(&mut self, below: u32) -> u32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        u32::try_from(self.0 % u64::from(below)).expect("below fits")
    }

    fn keys(&mut self) -> Vec<u32> {
        let count = self.next(6);
        (0..count).map(|_| self.next(KEYS)).collect()
    }
}

fn hammer(store: &Store, own_holder: u32, seed: u64) {
    let mut steps = Steps(seed);
    let mut lease = None;
    for _ in 0..ROUNDS {
        match steps.next(6) {
            0 => {
                let keys = steps.keys();
                store.with(|cache| cache.reconcile(own_holder, keys));
            }
            1 => {
                let key = steps.next(KEYS);
                store.with(|cache| cache.insert(key, Asset(1 + key as usize)));
            }
            2 => store.with(|cache| cache.set_pool_budget(steps.next(64) as usize)),
            3 => lease = Some(store.lease(SHARED_HOLDER)),
            4 => {
                if let Some(lease) = &lease {
                    lease.reconcile(steps.keys());
                }
            }
            _ => lease = None,
        }
        store.with(|cache| cache.check_invariants());
    }
}

#[test]
fn concurrent_reconciles_inserts_budgets_and_leases_keep_every_count_exact() {
    let store = Store::new(32);
    let handles = (0..THREADS)
        .map(|thread_index| {
            let store = store.clone();
            thread::spawn(move || {
                hammer(&store, thread_index, 0x9E37_79B9 + u64::from(thread_index))
            })
        })
        .collect();
    join_all(handles);
    store.with(|cache| {
        cache.check_invariants();
        for holder in 0..THREADS {
            cache.release_holder(&holder);
        }
        assert_eq!(
            cache.held_count(&SHARED_HOLDER),
            0,
            "every lease was dropped"
        );
        cache.set_pool_budget(0);
        assert!(
            cache.is_empty(),
            "nothing is held, so a pool of 0 frees all"
        );
        cache.check_invariants();
    });
}

#[test]
fn a_lease_dropped_inside_with_ends_when_that_with_finishes() {
    let store = Store::new(0);
    let lease = store.lease(1);
    lease.reconcile([7]);
    store.with(|cache| cache.insert(7, Asset(10)));
    store.with(|cache| {
        drop(lease);
        assert!(
            cache.is_held(&7),
            "the cache is locked here, so the end waits"
        );
    });
    store.with(|cache| assert!(cache.is_empty()));
}

#[test]
fn an_old_lease_ending_while_a_new_one_starts_on_another_thread_changes_nothing() {
    let store = Store::new(0);
    let old_lease = store.lease(1);
    old_lease.reconcile([5]);
    let (locked_tx, locked_rx) = mpsc::channel();
    let (dropped_tx, dropped_rx) = mpsc::channel::<()>();
    let replacer = {
        let store = store.clone();
        thread::spawn(move || {
            store.with(|cache| {
                locked_tx.send(()).expect("signal locked");
                dropped_rx.recv().expect("wait for the drop");
                let generation = cache.start_lease(1);
                cache.reconcile_leased(1, generation, [6]);
            });
        })
    };
    locked_rx.recv().expect("replacer holds the cache");
    drop(old_lease);
    dropped_tx.send(()).expect("signal dropped");
    join_all(vec![replacer]);
    store.with(|cache| {
        assert!(
            cache.is_held_by(&1, &6),
            "the old lease's late end left the new set alone"
        );
        assert!(!cache.is_held(&5));
        cache.check_invariants();
    });
}

#[test]
fn a_replaced_lease_can_no_longer_change_what_its_holder_shows() {
    let store = Store::new(0);
    let first = store.lease(1);
    let second = store.lease(1);
    assert_eq!(second.reconcile([3]), vec![3]);
    assert!(first.reconcile([4]).is_empty());
    drop(first);
    store.with(|cache| assert!(cache.is_held_by(&1, &3)));
    assert_eq!(second.holder(), &1);
    drop(second);
    store.with(|cache| assert_eq!(cache.held_count(&1), 0));
}

#[test]
fn a_load_finishing_on_another_thread_after_its_view_moved_on_is_never_stored() {
    let store = Store::new(0);
    store.with(|cache| cache.reconcile(1, [9]));
    let (moved_tx, moved_rx) = mpsc::channel();
    let loader = {
        let store = store.clone();
        thread::spawn(move || {
            moved_rx.recv().expect("wait for the view to move on");
            store.with(|cache| cache.insert(9, Asset(10)))
        })
    };
    store.with(|cache| cache.reconcile(1, [10]));
    moved_tx.send(()).expect("signal moved");
    let deadline = Instant::now() + JOIN_DEADLINE;
    while !loader.is_finished() {
        assert!(Instant::now() < deadline, "loader deadlocked");
        thread::yield_now();
    }
    assert_eq!(loader.join().expect("loader"), None);
    store.with(|cache| assert!(cache.is_empty()));
}
