//! Plugins registered without starting them, and what happens when they change while they start
//! (race tests, RULES.md section 9). Every wait has a deadline: a deadlock fails the test.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use core_model::{HomePage, LoadDetails, MainPageEntry, PlayableLinks, ProviderInfo, SearchPage};
use extension_api::{GatewayError, ProviderGateway};

use crate::plugin_worker_maps::Worker;
use crate::PluginWorkerPool;

const DEADLINE: Duration = Duration::from_secs(10);

/// What the workers of one test share.
#[derive(Default)]
struct World {
    /// While true, `load_extension` waits until it is opened or the worker is shut down.
    held: Mutex<bool>,
    changed: Condvar,
    /// Loads that have begun.
    loading: AtomicUsize,
    /// Loads running now, and the most at once.
    loads_now: AtomicUsize,
    loads_peak: AtomicUsize,
    alive: AtomicUsize,
    spawned: AtomicUsize,
}

impl World {
    fn hold_loads(&self, held: bool) {
        *self.held.lock().unwrap_or_else(PoisonError::into_inner) = held;
        self.changed.notify_all();
    }

    fn wait_for_loads(&self, count: usize) {
        let deadline = Instant::now() + DEADLINE;
        while self.loading.load(Ordering::SeqCst) < count {
            assert!(Instant::now() < deadline, "the load never began");
            thread::yield_now();
        }
    }
}

struct SlowWorker {
    world: Arc<World>,
    closed: AtomicBool,
}

impl ProviderGateway for SlowWorker {
    fn load_extension(&self, path: &Path, _: bool) -> Result<Vec<ProviderInfo>, GatewayError> {
        let now = self.world.loads_now.fetch_add(1, Ordering::SeqCst) + 1;
        self.world.loads_peak.fetch_max(now, Ordering::SeqCst);
        self.world.loading.fetch_add(1, Ordering::SeqCst);
        let mut held = self
            .world
            .held
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        while *held && !self.closed.load(Ordering::SeqCst) {
            held = self
                .world
                .changed
                .wait_timeout(held, Duration::from_millis(5))
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
        drop(held);
        self.world.loads_now.fetch_sub(1, Ordering::SeqCst);
        if self.closed.load(Ordering::SeqCst) {
            return Err(GatewayError::Transport("the process ended".into()));
        }
        let name = path
            .file_stem()
            .map(|stem| stem.to_string_lossy().into_owned());
        Ok(vec![ProviderInfo {
            name: name.unwrap_or_default(),
            main_url: "https://fresh.test".to_owned(),
            ..ProviderInfo::default()
        }])
    }

    fn search(&self, _: &str, _: &str, _: u32) -> Result<SearchPage, GatewayError> {
        if self.closed.load(Ordering::SeqCst) {
            return Err(GatewayError::Transport("the process ended".into()));
        }
        Ok(SearchPage::default())
    }

    fn main_page(
        &self,
        _: &str,
        _: u32,
        _: &MainPageEntry,
    ) -> Result<Option<HomePage>, GatewayError> {
        Ok(None)
    }

    fn load(&self, _: &str, _: &str) -> Result<Option<LoadDetails>, GatewayError> {
        Ok(None)
    }

    fn load_links(&self, _: &str, _: &str) -> Result<PlayableLinks, GatewayError> {
        Ok(PlayableLinks::default())
    }

    fn extract(&self, _: &str, _: Option<&str>) -> Result<PlayableLinks, GatewayError> {
        Ok(PlayableLinks::default())
    }

    fn shutdown(&self) {
        if !self.closed.swap(true, Ordering::SeqCst) {
            self.world.alive.fetch_sub(1, Ordering::SeqCst);
            self.world.changed.notify_all();
        }
    }
}

fn pool_in(world: &Arc<World>, limit: Option<usize>) -> Arc<PluginWorkerPool> {
    let shared = Arc::clone(world);
    let pool = PluginWorkerPool::with_spawn(Arc::new(move |_| {
        shared.spawned.fetch_add(1, Ordering::SeqCst);
        shared.alive.fetch_add(1, Ordering::SeqCst);
        let worker: Worker = Arc::new(SlowWorker {
            world: Arc::clone(&shared),
            closed: AtomicBool::new(false),
        });
        worker
    }));
    pool.set_resident_worker_limit(limit);
    Arc::new(pool)
}

fn path_of(name: &str) -> PathBuf {
    PathBuf::from(format!("/ext/{name}.cs3"))
}

fn register(pool: &PluginWorkerPool, name: &str) {
    pool.register_parked(&path_of(name), false, &[name.to_owned()])
        .expect("registers");
}

/// Runs `work` on its own thread; the receiver fails the test when it does not end in time.
fn on_thread<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> mpsc::Receiver<T> {
    let (sender, receiver) = mpsc::channel();
    thread::spawn(move || {
        // The test may have failed and gone; nobody is left to tell.
        let _ = sender.send(work());
    });
    receiver
}

fn search_on_thread(
    pool: &Arc<PluginWorkerPool>,
    name: &'static str,
) -> mpsc::Receiver<Result<SearchPage, GatewayError>> {
    let pool = Arc::clone(pool);
    on_thread(move || pool.search(name, "q", 1))
}

#[test]
fn register_parked_starts_nothing_until_the_first_call() {
    let world = Arc::new(World::default());
    let pool = pool_in(&world, Some(1));
    register(&pool, "Alpha");
    register(&pool, "Beta");
    assert_eq!(world.spawned.load(Ordering::SeqCst), 0);
    pool.search("Alpha", "q", 1).expect("starts Alpha");
    assert_eq!(world.spawned.load(Ordering::SeqCst), 1);
    pool.search("Alpha", "q", 1).expect("Alpha still runs");
    assert_eq!(world.spawned.load(Ordering::SeqCst), 1);
}

#[test]
fn a_first_start_reports_what_the_plugin_registers_now_once() {
    let world = Arc::new(World::default());
    let pool = pool_in(&world, None);
    register(&pool, "Alpha");
    assert!(pool.plugins_with_reports().is_empty());
    pool.search("Alpha", "q", 1).expect("starts Alpha");
    assert_eq!(pool.plugins_with_reports(), vec![path_of("Alpha")]);
    let report = pool
        .take_reported_providers(&path_of("Alpha"))
        .expect("one");
    assert_eq!(report[0].main_url, "https://fresh.test");
    assert!(pool.take_reported_providers(&path_of("Alpha")).is_none());
}

#[test]
fn a_report_goes_with_the_plugin_that_made_it() {
    let world = Arc::new(World::default());
    let pool = pool_in(&world, None);
    register(&pool, "Alpha");
    pool.search("Alpha", "q", 1).expect("starts Alpha");
    pool.unload_extension(&path_of("Alpha")).expect("unloads");
    assert!(
        pool.take_reported_providers(&path_of("Alpha")).is_none(),
        "the next file at that path must not inherit it"
    );
}

#[test]
fn unloading_a_starting_plugin_ends_it_and_it_does_not_come_back() {
    let world = Arc::new(World::default());
    let pool = pool_in(&world, Some(1));
    register(&pool, "Alpha");
    world.hold_loads(true);
    let search = search_on_thread(&pool, "Alpha");
    world.wait_for_loads(1);
    let unload = {
        let pool = Arc::clone(&pool);
        on_thread(move || pool.unload_extension(&path_of("Alpha")))
    };
    unload
        .recv_timeout(DEADLINE)
        .expect("the uninstall does not wait for the whole load")
        .expect("unloads");
    assert_eq!(
        world.alive.load(Ordering::SeqCst),
        0,
        "nothing holds the plugin's file once the uninstall goes on"
    );
    assert!(search.recv_timeout(DEADLINE).expect("ends").is_err());
    assert!(matches!(
        pool.search("Alpha", "q", 1),
        Err(GatewayError::Unavailable(_))
    ));
}

#[test]
fn an_update_during_a_start_leaves_only_the_new_version_running() {
    let world = Arc::new(World::default());
    let pool = pool_in(&world, Some(2));
    register(&pool, "Alpha");
    world.hold_loads(true);
    let search = search_on_thread(&pool, "Alpha");
    world.wait_for_loads(1);
    let update = {
        let pool = Arc::clone(&pool);
        on_thread(move || pool.load_extension(&path_of("Alpha"), false))
    };
    world.wait_for_loads(2);
    world.hold_loads(false);
    update.recv_timeout(DEADLINE).expect("ends").expect("loads");
    assert!(search.recv_timeout(DEADLINE).expect("ends").is_err());
    assert_eq!(world.alive.load(Ordering::SeqCst), 1);
    pool.search("Alpha", "q", 1)
        .expect("the new version answers");
    assert_eq!(world.spawned.load(Ordering::SeqCst), 2);
}

#[test]
fn closing_the_app_ends_a_plugin_that_is_starting() {
    let world = Arc::new(World::default());
    let pool = pool_in(&world, Some(1));
    register(&pool, "Alpha");
    world.hold_loads(true);
    let search = search_on_thread(&pool, "Alpha");
    world.wait_for_loads(1);
    pool.shutdown();
    assert!(search.recv_timeout(DEADLINE).expect("ends").is_err());
    assert_eq!(world.alive.load(Ordering::SeqCst), 0);
}

#[test]
fn many_first_calls_to_one_plugin_start_it_once() {
    let world = Arc::new(World::default());
    let pool = pool_in(&world, None);
    register(&pool, "Alpha");
    world.hold_loads(true);
    let calls: Vec<_> = (0..8).map(|_| search_on_thread(&pool, "Alpha")).collect();
    world.wait_for_loads(1);
    world.hold_loads(false);
    for call in calls {
        call.recv_timeout(DEADLINE).expect("ends").expect("answers");
    }
    assert_eq!(world.spawned.load(Ordering::SeqCst), 1);
}

#[test]
fn starts_run_side_by_side_up_to_the_limit() {
    for (limit, expected) in [(Some(1), 1), (Some(2), 2), (None, 3)] {
        let world = Arc::new(World::default());
        let pool = pool_in(&world, limit);
        let names = ["Alpha", "Beta", "Gamma"];
        names.iter().for_each(|name| register(&pool, name));
        world.hold_loads(true);
        let calls: Vec<_> = names.map(|name| search_on_thread(&pool, name)).into();
        world.wait_for_loads(expected);
        world.hold_loads(false);
        for call in calls {
            call.recv_timeout(DEADLINE).expect("ends").expect("answers");
        }
        assert_eq!(
            world.loads_peak.load(Ordering::SeqCst),
            expected,
            "limit {limit:?}"
        );
    }
}

#[test]
fn a_plugin_loaded_aside_does_not_stop_the_resident_one() {
    let world = Arc::new(World::default());
    let pool = pool_in(&world, Some(1));
    register(&pool, "Home");
    pool.search("Home", "q", 1).expect("starts Home");
    pool.load_extension_aside(&path_of("Extra"), false)
        .expect("loads aside");
    pool.search("Home", "q", 1).expect("Home answers");
    assert_eq!(world.alive.load(Ordering::SeqCst), 2);
    assert_eq!(
        world.spawned.load(Ordering::SeqCst),
        2,
        "Home was not restarted"
    );
    pool.release_aside(&path_of("Extra"));
    assert_eq!(world.alive.load(Ordering::SeqCst), 1);
    pool.search("Home", "q", 1).expect("Home answers");
    assert_eq!(
        world.spawned.load(Ordering::SeqCst),
        2,
        "Extra was the one parked"
    );
}

/// Searches, unloads and registers one plugin from many threads: calls may fail (the plugin is
/// gone half of the time), but nothing hangs and no process outlives the plugin.
#[test]
fn stress_starts_against_uninstalls_leave_no_process_behind() {
    let world = Arc::new(World::default());
    let pool = pool_in(&world, Some(2));
    let threads: Vec<_> = (0..6usize)
        .map(|index| {
            let pool = Arc::clone(&pool);
            on_thread(move || {
                for round in 0..200usize {
                    let name = if (index + round) % 2 == 0 {
                        "Alpha"
                    } else {
                        "Beta"
                    };
                    match index % 3 {
                        0 => register(&pool, name),
                        1 => pool.unload_extension(&path_of(name)).unwrap_or(()),
                        // Half of these find the plugin gone, which is the point.
                        _ => drop(pool.search(name, "q", 1)),
                    }
                }
            })
        })
        .collect();
    for thread in threads {
        thread.recv_timeout(DEADLINE).expect("a deadlock");
    }
    for name in ["Alpha", "Beta"] {
        pool.unload_extension(&path_of(name)).expect("unloads");
    }
    assert_eq!(world.alive.load(Ordering::SeqCst), 0, "a process leaked");
}
