//! Race test (RULES.md section 9): the viewer trusts a plugin and takes that back while the app keeps asking it.
//! The pool, the starts and the homes work together as in the app; only the processes and the disk are made up.

use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::Duration;

use core_model::{
    HomePage, LoadDetails, MainPageEntry, PlayableLinks, ProviderInfo, SearchPage, SearchResult,
};
use extension_api::{GatewayError, ProviderGateway};

use crate::plugin_data_move::tests::{FakeDisk, FakeSides};
use crate::plugin_folders::Side;
use crate::plugin_homes::{HomeLease, PluginHomes};
use crate::PluginWorkerPool;

const PLUGIN: &str = "SampleCine.cs3";
const COUNT: &str = "SampleCine_count";

/// A plugin's process that counts one up in its settings for every search, and ends when it is told to.
struct CountingWorker {
    side: Side,
    disk: Arc<FakeDisk>,
    /// Held while a search writes: a process that has ended writes nothing any more.
    lease: Mutex<Option<HomeLease>>,
}

impl ProviderGateway for CountingWorker {
    fn load_extension(&self, _: &Path, trusted: bool) -> Result<Vec<ProviderInfo>, GatewayError> {
        assert_eq!(self.side, Side::of(trusted), "started for the other kind");
        Ok(vec![ProviderInfo {
            name: "SampleCine".into(),
            main_url: String::new(),
            lang: "en".into(),
            types: Vec::new(),
            has_main_page: false,
            main_page: Vec::new(),
            has_settings: true,
            sequential_main_page: false,
            sequential_main_page_delay: 0,
        }])
    }

    fn search(&self, _: &str, _: &str, _: u32) -> Result<SearchPage, GatewayError> {
        let running = self.lease.lock().unwrap_or_else(PoisonError::into_inner);
        if running.is_none() {
            return Err(GatewayError::Transport("the process has ended".into()));
        }
        // Written at the end: data moved away while the plugin works are missed.
        thread::sleep(Duration::from_millis(3));
        self.disk.with(self.side, |stored| {
            let count = stored.get_mut(COUNT).expect("the plugin's settings");
            *count = (count.parse::<usize>().expect("a number") + 1).to_string();
        });
        Ok(SearchPage {
            items: Vec::<SearchResult>::new(),
            has_next: false,
        })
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
        Err(GatewayError::Unavailable("not asked for".into()))
    }

    fn extract(&self, _: &str, _: Option<&str>) -> Result<PlayableLinks, GatewayError> {
        Err(GatewayError::Unavailable("not asked for".into()))
    }

    fn shutdown(&self) {
        let ended = self
            .lease
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        if let Some(lease) = ended {
            lease.release();
        }
    }
}

#[test]
fn trust_switched_while_the_plugin_works_loses_nothing() {
    const SWITCHES: usize = 40;
    const SEARCHERS: usize = 4;
    let folder = std::env::temp_dir().join(format!("cs_trust_switch_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    let disk = FakeDisk::new(&[(COUNT, "0")], &[]);
    let homes = PluginHomes::new(folder.clone(), Box::new(FakeSides(Arc::clone(&disk))))
        .waiting(Duration::from_secs(60));
    let stored = Arc::clone(&disk);
    let pool = PluginWorkerPool::with_start(Arc::new(move |path, trusted| {
        let side = Side::of(trusted);
        let lease = homes.settle(path, side)?;
        Ok(Arc::new(CountingWorker {
            side,
            disk: Arc::clone(&stored),
            lease: Mutex::new(Some(lease)),
        }))
    }));
    let (done, answered) = (AtomicBool::new(false), AtomicUsize::new(0));
    pool.load_extension(Path::new(PLUGIN), false)
        .expect("loads");
    thread::scope(|all| {
        for _ in 0..SEARCHERS {
            all.spawn(|| {
                while !done.load(Ordering::SeqCst) {
                    // Refused while the plugin is changed over; never counted then.
                    if pool.search("SampleCine", "", 1).is_ok() {
                        answered.fetch_add(1, Ordering::SeqCst);
                    }
                }
            });
        }
        for switch in 0..SWITCHES {
            let trusted = switch % 2 == 0;
            let before = answered.load(Ordering::SeqCst);
            pool.load_extension(Path::new(PLUGIN), trusted)
                .expect("changes over");
            while answered.load(Ordering::SeqCst) == before {
                thread::yield_now();
            }
        }
        done.store(true, Ordering::SeqCst);
    });
    assert!(disk.stored(Side::Trusted).is_empty(), "nothing left behind");
    let counted = answered.load(Ordering::SeqCst).to_string();
    assert_eq!(disk.stored(Side::Untrusted)[COUNT], counted);
    pool.shutdown();
    let _ = std::fs::remove_dir_all(&folder);
}
