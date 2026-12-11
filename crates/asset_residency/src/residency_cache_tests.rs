use super::{ResidencyCache, Weighed, MAX_ENTRIES};

#[derive(Debug, Clone, PartialEq, Eq)]
struct Asset(usize);

impl Weighed for Asset {
    fn weight_bytes(&self) -> usize {
        self.0
    }
}

type Cache = ResidencyCache<&'static str, u8, Asset>;

const LIST: u8 = 1;
const OTHER: u8 = 2;

fn cache_with(pool: usize) -> Cache {
    ResidencyCache::new(pool)
}

#[test]
fn reconcile_returns_only_the_keys_not_in_memory_yet() {
    let mut cache = cache_with(0);
    let mut missing = cache.reconcile(LIST, ["a", "b"]);
    missing.sort_unstable();
    assert_eq!(missing, ["a", "b"]);
    cache.insert("a", Asset(10));
    assert_eq!(cache.reconcile(LIST, ["a", "b"]), ["b"]);
    cache.check_invariants();
}

#[test]
fn insert_of_a_key_nobody_holds_is_dropped_not_stored() {
    let mut cache = cache_with(1_000);
    assert_eq!(cache.insert("late", Asset(10)), None);
    assert!(cache.is_empty());
    cache.check_invariants();
}

#[test]
fn a_load_finishing_after_its_view_moved_on_is_dropped() {
    let mut cache = cache_with(1_000);
    cache.reconcile(LIST, ["a"]);
    cache.reconcile(LIST, ["b"]);
    assert_eq!(cache.insert("a", Asset(10)), None);
    assert_eq!(cache.len(), 0);
    cache.check_invariants();
}

#[test]
fn insert_of_a_stored_key_returns_the_shared_value() {
    let mut cache = cache_with(0);
    cache.reconcile(LIST, ["a"]);
    cache.reconcile(OTHER, ["a"]);
    assert_eq!(cache.insert("a", Asset(10)), Some(Asset(10)));
    assert_eq!(cache.insert("a", Asset(99)), Some(Asset(10)));
    assert_eq!(cache.stored_bytes(), 10);
    cache.check_invariants();
}

#[test]
fn a_pool_of_zero_frees_an_asset_the_moment_its_last_holder_lets_go() {
    let mut cache = cache_with(0);
    cache.reconcile(LIST, ["a"]);
    cache.reconcile(OTHER, ["a"]);
    cache.insert("a", Asset(10));
    cache.release_holder(&LIST);
    assert_eq!(cache.len(), 1, "still held by the other view");
    cache.release_holder(&OTHER);
    assert!(cache.is_empty());
    cache.check_invariants();
}

#[test]
fn the_pool_keeps_released_assets_up_to_its_budget_least_recently_used_out_first() {
    let mut cache = cache_with(20);
    cache.reconcile(LIST, ["a", "b", "c"]);
    for key in ["a", "b", "c"] {
        cache.insert(key, Asset(10));
    }
    cache.get(&"a");
    cache.release_holder(&LIST);
    assert_eq!(cache.pooled_bytes(), 20);
    assert!(cache.get(&"b").is_none(), "least recently used goes first");
    assert!(cache.get(&"a").is_some() && cache.get(&"c").is_some());
    cache.check_invariants();
}

#[test]
fn held_assets_are_never_evicted_even_far_over_the_pool_budget() {
    let mut cache = cache_with(0);
    let keys = ["a", "b", "c"];
    cache.reconcile(LIST, keys);
    for key in keys {
        cache.insert(key, Asset(1_000));
    }
    assert_eq!(cache.held_bytes(), 3_000);
    assert_eq!(cache.len(), 3);
    cache.check_invariants();
}

#[test]
fn a_smaller_pool_frees_at_once() {
    let mut cache = cache_with(100);
    cache.reconcile(LIST, ["a", "b"]);
    cache.insert("a", Asset(10));
    cache.insert("b", Asset(10));
    cache.reconcile(LIST, ["a"]);
    assert_eq!(cache.pooled_bytes(), 10);
    cache.set_pool_budget(0);
    assert_eq!(cache.pooled_bytes(), 0);
    assert_eq!(cache.len(), 1);
    assert_eq!(cache.pool_budget_bytes(), 0);
    cache.check_invariants();
}

#[test]
fn a_pooled_asset_shown_again_is_held_again_without_loading() {
    let mut cache = cache_with(100);
    cache.reconcile(LIST, ["a"]);
    cache.insert("a", Asset(10));
    cache.release_holder(&LIST);
    assert!(cache.reconcile(OTHER, ["a"]).is_empty());
    assert_eq!(cache.held_bytes(), 10);
    cache.set_pool_budget(0);
    assert_eq!(cache.len(), 1);
    cache.check_invariants();
}

#[test]
fn is_held_by_tells_holders_apart() {
    let mut cache = cache_with(0);
    cache.reconcile(LIST, ["a"]);
    assert!(cache.is_held_by(&LIST, &"a"));
    assert!(!cache.is_held_by(&OTHER, &"a"));
    assert!(cache.is_held(&"a"));
    assert_eq!(cache.held_count(&LIST), 1);
    assert_eq!(cache.held_count(&OTHER), 0);
}

#[test]
fn an_empty_reconcile_is_the_same_as_a_release() {
    let mut cache = cache_with(0);
    cache.reconcile(LIST, ["a"]);
    cache.insert("a", Asset(10));
    assert!(cache.reconcile(LIST, []).is_empty());
    assert!(cache.is_empty());
    assert_eq!(cache.held_count(&LIST), 0);
    cache.check_invariants();
}

#[test]
fn a_newer_lease_takes_over_and_the_older_one_can_change_nothing() {
    let mut cache = cache_with(0);
    let first = cache.start_lease(LIST);
    assert_eq!(cache.reconcile_leased(LIST, first, ["a"]), Some(vec!["a"]));
    cache.insert("a", Asset(10));
    let second = cache.start_lease(LIST);
    assert!(cache.is_empty(), "a new lease starts from nothing");
    assert_eq!(cache.reconcile_leased(LIST, second, ["b"]), Some(vec!["b"]));
    assert_eq!(cache.reconcile_leased(LIST, first, ["c"]), None);
    assert!(
        !cache.end_lease(&LIST, first),
        "a stale end changes nothing"
    );
    assert!(cache.is_held_by(&LIST, &"b"));
    assert!(cache.end_lease(&LIST, second));
    assert_eq!(cache.held_count(&LIST), 0);
    cache.check_invariants();
}

#[test]
fn an_ended_lease_cannot_reconcile_again() {
    let mut cache = cache_with(0);
    let lease = cache.start_lease(LIST);
    assert!(cache.end_lease(&LIST, lease));
    assert_eq!(cache.reconcile_leased(LIST, lease, ["a"]), None);
    assert!(!cache.end_lease(&LIST, lease));
}

#[test]
fn when_every_slot_is_held_a_new_asset_is_shown_but_not_kept() {
    let mut cache: ResidencyCache<usize, u8, Asset> = ResidencyCache::new(0);
    cache.reconcile(LIST, 0..=MAX_ENTRIES);
    for key in 0..MAX_ENTRIES {
        assert!(cache.insert(key, Asset(1)).is_some());
    }
    assert_eq!(cache.insert(MAX_ENTRIES, Asset(1)), Some(Asset(1)));
    assert_eq!(cache.len(), MAX_ENTRIES);
    cache.check_invariants();
}

#[test]
fn when_full_a_pooled_asset_makes_room_for_a_held_one() {
    let mut cache: ResidencyCache<usize, u8, Asset> = ResidencyCache::new(usize::MAX);
    cache.reconcile(LIST, 0..MAX_ENTRIES);
    for key in 0..MAX_ENTRIES {
        cache.insert(key, Asset(1));
    }
    cache.reconcile(LIST, 1..=MAX_ENTRIES);
    cache.insert(MAX_ENTRIES, Asset(1));
    assert_eq!(cache.len(), MAX_ENTRIES);
    assert!(cache.get(&0).is_none(), "the pooled one made room");
    cache.check_invariants();
}

#[test]
fn evict_pool_frees_every_pooled_asset_and_keeps_the_held_ones() {
    let mut cache = cache_with(1_000);
    cache.reconcile(LIST, ["a", "b", "c"]);
    for key in ["a", "b", "c"] {
        cache.insert(key, Asset(10));
    }
    cache.reconcile(LIST, ["a"]);
    assert_eq!(cache.evict_pool(), 2);
    assert_eq!(cache.len(), 1);
    assert_eq!(
        cache.pool_budget_bytes(),
        1_000,
        "the budget itself is unchanged"
    );
    cache.check_invariants();
}

#[test]
fn release_all_holders_then_evict_pool_empties_the_cache() {
    let mut cache = cache_with(1_000);
    cache.reconcile(LIST, ["a"]);
    cache.reconcile(OTHER, ["b"]);
    cache.insert("a", Asset(10));
    cache.insert("b", Asset(10));
    let lease = cache.start_lease(3);
    cache.reconcile_leased(3, lease, ["c"]);
    cache.release_all_holders();
    assert_eq!(cache.held_bytes(), 0);
    assert_eq!(cache.evict_pool(), 2);
    assert!(cache.is_empty());
    assert_eq!(
        cache.reconcile_leased(3, lease, ["c"]),
        Some(vec!["c"]),
        "the lease is still current"
    );
    cache.check_invariants();
}
