//! Headless bridge tests for provider `has_main_page` filtering across Startup, Home,
//! provider refresh/uninstall, and Search inclusion.

use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use core_model::{
    HomePage, HomePageSection, InstalledExtension, LoadDetails, MainPageEntry, PlayableLinks,
    ProviderInfo, SearchPage, SearchResult,
};
use extension_api::{GatewayError, ProviderGateway};
use slint::Model;
use storage::InstalledExtensionStore;

use crate::bridge::catalog_events::show_startup_done;
use crate::bridge::event_dispatch::drain_events;
use crate::bridge::extension_catalog::refresh_providers;
use crate::bridge::home_loading::load_home;
use crate::bridge::test_bridge::TestBridge;
use crate::bridge::title_search::enabled_providers;

/// Records `main_page` calls and serves configured providers per extension file name.
struct RecordingGateway {
    by_file: HashMap<String, Vec<ProviderInfo>>,
    main_page_calls: Mutex<Vec<String>>,
}

impl RecordingGateway {
    fn new(entries: Vec<(&str, Vec<ProviderInfo>)>) -> Self {
        let by_file = entries
            .into_iter()
            .map(|(file, providers)| (file.to_owned(), providers))
            .collect();
        Self {
            by_file,
            main_page_calls: Mutex::new(Vec::new()),
        }
    }

    fn recorded_main_pages(&self) -> Vec<String> {
        self.main_page_calls.lock().expect("lock").clone()
    }
}

impl ProviderGateway for RecordingGateway {
    fn load_extension(&self, path: &Path, _: bool) -> Result<Vec<ProviderInfo>, GatewayError> {
        let file = path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or_default();
        Ok(self.by_file.get(file).cloned().unwrap_or_default())
    }

    fn unload_extension(&self, _: &Path) -> Result<(), GatewayError> {
        Ok(())
    }

    fn search(&self, provider: &str, _: &str, _: u32) -> Result<SearchPage, GatewayError> {
        Ok(SearchPage {
            items: vec![SearchResult {
                name: format!("Hit from {provider}"),
                url: format!("https://example.test/{provider}/hit"),
                api_name: provider.to_owned(),
                ..SearchResult::default()
            }],
            has_next: false,
        })
    }

    fn main_page(
        &self,
        provider: &str,
        _: u32,
        entry: &MainPageEntry,
    ) -> Result<Option<HomePage>, GatewayError> {
        self.main_page_calls
            .lock()
            .expect("lock")
            .push(provider.to_owned());
        Ok(Some(HomePage {
            items: vec![HomePageSection {
                name: entry.name.clone(),
                list: vec![SearchResult {
                    name: format!("Featured on {provider}"),
                    url: format!("https://example.test/{provider}/featured"),
                    api_name: provider.to_owned(),
                    ..SearchResult::default()
                }],
                is_horizontal_images: false,
            }],
            has_next: false,
        }))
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

fn search_only_provider(name: &str) -> ProviderInfo {
    ProviderInfo {
        name: name.to_owned(),
        types: vec!["Movie".to_owned()],
        has_main_page: false,
        // Mirrors MainAPI's default dummy entry when hasMainPage == false.
        main_page: vec![MainPageEntry::default()],
        ..ProviderInfo::default()
    }
}

fn homepage_provider(name: &str) -> ProviderInfo {
    ProviderInfo {
        name: name.to_owned(),
        types: vec!["Movie".to_owned()],
        has_main_page: true,
        main_page: vec![MainPageEntry {
            name: "Popular".to_owned(),
            data: "popular".to_owned(),
            horizontal_images: false,
        }],
        ..ProviderInfo::default()
    }
}

fn plant_extension(bridge: &TestBridge, file_name: &str, internal_name: &str) {
    let dir = bridge.extensions_dir();
    std::fs::create_dir_all(&dir).expect("extensions dir");
    std::fs::write(dir.join(file_name), b"stub").expect("plugin file");
    InstalledExtensionStore::new(Arc::clone(&bridge.database))
        .upsert(&InstalledExtension {
            file_name: file_name.to_owned(),
            internal_name: internal_name.to_owned(),
            repository_url: Some("https://repo.test/plugins.json".to_owned()),
            version: 1,
            trusted: false,
            icon_url: None,
            installed_at_ms: 1,
            declared_types: Some(vec!["Movie".to_owned()]),
            file_sha256: None,
        })
        .expect("record extension");
}

fn wait_for_home_done(bridge: &TestBridge) {
    let deadline = Instant::now() + Duration::from_secs(3);
    while Instant::now() < deadline {
        drain_events(&bridge.ctx, &bridge.ui);
        if !bridge.ui.get_home_loading() && !bridge.ui.get_starting() {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("timed out waiting for Home to finish loading");
}

fn provider_names(bridge: &TestBridge) -> Vec<String> {
    bridge
        .ui
        .get_providers()
        .iter()
        .map(|name| name.to_string())
        .collect()
}

fn setup_mixed_bridge(label: &str) -> (TestBridge, Arc<RecordingGateway>) {
    let gateway = Arc::new(RecordingGateway::new(vec![
        (
            "01_search_only.cs3",
            vec![search_only_provider("ExampleSearchOnly")],
        ),
        ("02_sample_cine.cs3", vec![homepage_provider("SampleCine")]),
    ]));
    let bridge = TestBridge::with_gateway(label, gateway.clone());
    plant_extension(&bridge, "01_search_only.cs3", "ExampleSearchOnly");
    plant_extension(&bridge, "02_sample_cine.cs3", "SampleCine");
    bridge
        .ctx
        .services
        .extensions
        .load_installed()
        .expect("load");
    (bridge, gateway)
}

#[test]
fn startup_excludes_search_only_from_home_but_keeps_it_in_search() {
    let (bridge, gateway) = setup_mixed_bridge("mixed_home_flag");

    show_startup_done(&bridge.ctx, &bridge.ui, None);
    wait_for_home_done(&bridge);

    assert!(bridge.ui.get_has_installed_providers());
    assert_eq!(provider_names(&bridge), vec!["SampleCine"]);
    assert_eq!(bridge.ui.get_selected_provider().as_str(), "SampleCine");
    assert_eq!(bridge.ui.get_home_shelves().row_count(), 1);
    assert_eq!(gateway.recorded_main_pages(), vec!["SampleCine"]);

    let search_names: Vec<String> = enabled_providers(&bridge.ctx.services, "SampleCine")
        .into_iter()
        .map(|info| info.name)
        .collect();
    assert!(search_names.contains(&"ExampleSearchOnly".to_owned()));
    assert!(search_names.contains(&"SampleCine".to_owned()));
}

#[test]
fn startup_with_only_search_only_providers_finishes_cleanly_without_calling_main_page() {
    let gateway = Arc::new(RecordingGateway::new(vec![(
        "01_search_only.cs3",
        vec![search_only_provider("ExampleSearchOnly")],
    )]));
    let bridge = TestBridge::with_gateway("search_only_home_flag", gateway.clone());
    plant_extension(&bridge, "01_search_only.cs3", "ExampleSearchOnly");
    bridge
        .ctx
        .services
        .extensions
        .load_installed()
        .expect("load");

    show_startup_done(&bridge.ctx, &bridge.ui, None);
    drain_events(&bridge.ctx, &bridge.ui);

    assert!(bridge.ui.get_has_installed_providers());
    assert!(provider_names(&bridge).is_empty());
    assert_eq!(bridge.ui.get_selected_provider().as_str(), "");
    assert!(!bridge.ui.get_starting());
    assert!(!bridge.ui.get_home_loading());
    assert!(gateway.recorded_main_pages().is_empty());

    let search_names: Vec<String> = enabled_providers(&bridge.ctx.services, "")
        .into_iter()
        .map(|info| info.name)
        .collect();
    assert_eq!(search_names, vec!["ExampleSearchOnly"]);
}

#[test]
fn saved_search_only_home_provider_falls_back_to_first_homepage_provider() {
    let (bridge, gateway) = setup_mixed_bridge("saved_search_only_fallback");
    bridge
        .ctx
        .services
        .settings
        .set_home_provider("ExampleSearchOnly")
        .expect("save preference");

    show_startup_done(&bridge.ctx, &bridge.ui, None);
    wait_for_home_done(&bridge);

    assert_eq!(bridge.ui.get_selected_provider().as_str(), "SampleCine");
    assert_eq!(gateway.recorded_main_pages(), vec!["SampleCine"]);
}

#[test]
fn uninstalling_last_homepage_provider_clears_home_while_keeping_search_only_installed() {
    let (bridge, gateway) = setup_mixed_bridge("uninstall_last_home_provider");

    show_startup_done(&bridge.ctx, &bridge.ui, None);
    wait_for_home_done(&bridge);
    assert_eq!(bridge.ui.get_home_shelves().row_count(), 1);

    let sample_cine = bridge
        .ctx
        .services
        .extensions
        .installed()
        .expect("installed")
        .into_iter()
        .find(|ext| ext.file_name == "02_sample_cine.cs3")
        .expect("sample cine installed");
    bridge
        .ctx
        .services
        .extensions
        .uninstall(&sample_cine)
        .expect("uninstall");

    refresh_providers(&bridge.ctx, &bridge.ui);
    load_home(&bridge.ctx);
    drain_events(&bridge.ctx, &bridge.ui);

    assert!(bridge.ui.get_has_installed_providers());
    assert!(provider_names(&bridge).is_empty());
    assert_eq!(bridge.ui.get_selected_provider().as_str(), "");
    assert_eq!(bridge.ui.get_home_shelves().row_count(), 0);
    assert_eq!(gateway.recorded_main_pages(), vec!["SampleCine"]);
}
