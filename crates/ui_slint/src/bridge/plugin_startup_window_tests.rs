//! Launch on a real window: Home comes before the plugins it does not need.

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use core_model::{
    HomePage, HomePageSection, InstalledExtension, LoadDetails, MainPageEntry, PlayableLinks,
    ProviderInfo, SearchPage, SearchResult,
};
use extension_api::{GatewayError, ProviderGateway};
use slint::Model;
use storage::InstalledExtensionStore;

use crate::bridge::event_dispatch::drain_events;
use crate::bridge::plugin_startup::{show_known_home, start_extensions, stop_waiting_when_late};
use crate::bridge::session::Session;
use crate::bridge::test_bridge::TestBridge;

/// Writes down what the app asked for, in order. `AggregatorProvider` registers nothing; every
/// other plugin registers one Home provider named after it.
#[derive(Default)]
struct LoggingGateway {
    asked: Mutex<Vec<String>>,
    loaded: Mutex<Vec<(std::path::PathBuf, Vec<ProviderInfo>)>>,
    offline: AtomicBool,
}

impl LoggingGateway {
    fn log(&self, what: &str, name: &str) {
        self.asked
            .lock()
            .expect("lock")
            .push(format!("{what} {name}"));
    }

    fn take_log(&self) -> Vec<String> {
        std::mem::take(&mut *self.asked.lock().expect("lock"))
    }
}

fn stem(path: &Path) -> String {
    path.file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .unwrap_or_default()
}

fn registered_by(name: &str) -> Vec<ProviderInfo> {
    if name == "AggregatorProvider" {
        return Vec::new();
    }
    vec![ProviderInfo {
        name: name.to_owned(),
        types: vec!["Movie".to_owned()],
        has_main_page: true,
        main_page: vec![MainPageEntry {
            name: "Popular".to_owned(),
            ..MainPageEntry::default()
        }],
        ..ProviderInfo::default()
    }]
}

impl ProviderGateway for LoggingGateway {
    fn load_extension(&self, path: &Path, _: bool) -> Result<Vec<ProviderInfo>, GatewayError> {
        let name = stem(path);
        self.log("load", &name);
        let providers = registered_by(&name);
        let mut loaded = self.loaded.lock().expect("lock");
        loaded.push((path.to_path_buf(), providers.clone()));
        Ok(providers)
    }

    fn register_parked(&self, path: &Path, _: bool, _: &[String]) -> Result<(), GatewayError> {
        self.log("known", &stem(path));
        Ok(())
    }

    fn take_reported_providers(&self, path: &Path) -> Option<Vec<ProviderInfo>> {
        let mut loaded = self.loaded.lock().expect("lock");
        let index = loaded.iter().position(|(known, _)| known == path)?;
        Some(loaded.remove(index).1)
    }

    fn main_page(
        &self,
        provider: &str,
        _: u32,
        entry: &MainPageEntry,
    ) -> Result<Option<HomePage>, GatewayError> {
        self.log("home", provider);
        if self.offline.load(Ordering::SeqCst) {
            return Err(GatewayError::Unavailable("offline".to_owned()));
        }
        Ok(Some(HomePage {
            items: vec![HomePageSection {
                name: entry.name.clone(),
                list: vec![SearchResult {
                    name: "Example Title".to_owned(),
                    url: "https://example.test/title".to_owned(),
                    api_name: provider.to_owned(),
                    ..SearchResult::default()
                }],
                is_horizontal_images: false,
            }],
            has_next: false,
        }))
    }

    fn search(&self, _: &str, _: &str, _: u32) -> Result<SearchPage, GatewayError> {
        Ok(SearchPage::default())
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
}

fn installed(label: &str, names: &[&str]) -> (TestBridge, Arc<LoggingGateway>) {
    let gateway = Arc::new(LoggingGateway::default());
    let bridge = TestBridge::with_gateway(label, gateway.clone());
    let dir = bridge.extensions_dir();
    std::fs::create_dir_all(&dir).expect("extensions dir");
    let store = InstalledExtensionStore::new(Arc::clone(&bridge.database));
    for name in names {
        let file_name = format!("{name}.cs3");
        std::fs::write(dir.join(&file_name), b"stub").expect("plugin file");
        store
            .upsert(&InstalledExtension {
                file_name,
                internal_name: (*name).to_owned(),
                version: 1,
                declared_types: Some(vec!["Movie".to_owned()]),
                ..InstalledExtension::default()
            })
            .expect("record");
    }
    (bridge, gateway)
}

/// Runs the UI's event loop by hand until the plugins and Home have settled.
fn launch(bridge: &TestBridge, gateway: &LoggingGateway, last: &str) -> Vec<String> {
    bridge.ui.set_starting(true);
    start_extensions(&bridge.ctx);
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut asked = Vec::new();
    while Instant::now() < deadline {
        drain_events(&bridge.ctx, &bridge.ui);
        asked.append(&mut gateway.take_log());
        if asked.iter().any(|line| line == last) && !bridge.ui.get_starting() {
            return asked;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("the launch never got to '{last}': {asked:?}");
}

#[test]
fn a_first_launch_loads_every_plugin_and_then_home() {
    let (bridge, gateway) = installed("launch_first", &["AggregatorProvider", "SampleCine"]);
    let asked = launch(&bridge, &gateway, "home SampleCine");
    assert_eq!(
        asked,
        [
            "load AggregatorProvider",
            "load SampleCine",
            "home SampleCine"
        ]
    );
}

#[test]
fn a_later_launch_shows_home_before_the_plugins_it_does_not_need() {
    let (bridge, gateway) = installed("launch_later", &["AggregatorProvider", "SampleCine"]);
    // The earlier run: both load, and what they registered is saved.
    let extensions = &bridge.ctx.services.extensions;
    extensions.load_installed().expect("loads");
    gateway.take_log();
    let asked = launch(&bridge, &gateway, "load AggregatorProvider");
    assert_eq!(
        asked,
        [
            "known SampleCine",
            "home SampleCine",
            "load AggregatorProvider"
        ]
    );
    assert_eq!(bridge.ui.get_home_shelves().row_count(), 1);
}

#[test]
fn a_new_plugin_does_not_hold_back_the_home_the_viewer_chose() {
    let (bridge, gateway) = installed("launch_new", &["SampleCine"]);
    let services = &bridge.ctx.services;
    services.extensions.load_installed().expect("loads");
    services
        .settings
        .set_home_provider("SampleCine")
        .expect("chosen");
    gateway.take_log();
    let file_name = "AnotherCine.cs3".to_owned();
    std::fs::write(bridge.extensions_dir().join(&file_name), b"new").expect("plugin file");
    InstalledExtensionStore::new(Arc::clone(&bridge.database))
        .upsert(&InstalledExtension {
            file_name,
            internal_name: "AnotherCine".to_owned(),
            version: 1,
            declared_types: Some(vec!["Movie".to_owned()]),
            ..InstalledExtension::default()
        })
        .expect("record");
    let asked = launch(&bridge, &gateway, "load AnotherCine");
    assert_eq!(
        asked,
        ["known SampleCine", "home SampleCine", "load AnotherCine"]
    );
}

#[test]
fn a_later_launch_shows_the_saved_home_even_offline() {
    let (bridge, gateway) = installed("launch_saved", &["SampleCine"]);
    launch(&bridge, &gateway, "home SampleCine");
    // The app closes and starts again without a connection.
    let ui = &bridge.ui;
    ui.set_home_shelves(slint::ModelRc::default());
    *bridge.ctx.session.borrow_mut() = Session::default();
    gateway.offline.store(true, Ordering::SeqCst);
    launch(&bridge, &gateway, "home SampleCine");
    assert_eq!(ui.get_home_shelves().row_count(), 1);
    let deadline = Instant::now() + Duration::from_secs(5);
    while ui.get_home_loading() && Instant::now() < deadline {
        drain_events(&bridge.ctx, ui);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(ui.get_home_shelves().row_count(), 1);
    assert!(ui.get_app_notice().contains("Could not refresh Home"));
}

#[test]
fn a_slow_home_stops_holding_the_start_up_screen_once() {
    let (bridge, _gateway) = installed("launch_slow", &["SampleCine"]);
    let (ctx, ui) = (&bridge.ctx, &bridge.ui);
    ctx.services.extensions.load_installed().expect("loads");
    ui.set_starting(true);
    // Its answer is never picked up: Home stays on its way.
    show_known_home(ctx, ui, app_services::KnownPlugins::default(), None);
    let started = Instant::now();
    stop_waiting_when_late(ctx, ui, started);
    assert!(ui.get_starting(), "not late yet");
    assert!(ctx.session.borrow().pending_plugins.is_some());

    let late = started + Duration::from_secs(21);
    stop_waiting_when_late(ctx, ui, late);
    assert!(!ui.get_starting());
    assert!(
        ctx.session.borrow().pending_plugins.is_none(),
        "the other plugins load"
    );
    ui.set_starting(true);
    stop_waiting_when_late(ctx, ui, late);
    assert!(ui.get_starting(), "only once per launch");
}

#[test]
fn a_launch_leaves_nothing_behind_that_outlives_the_window() {
    let (bridge, gateway) = installed("launch_close", &["SampleCine"]);
    let owners = || std::rc::Rc::strong_count(&bridge.ctx.services);
    let before = owners();
    launch(&bridge, &gateway, "home SampleCine");
    // A waiting timer would keep the services until the process ends, when their threads are
    // gone already: the app then crashed while closing.
    assert_eq!(owners(), before);
}
