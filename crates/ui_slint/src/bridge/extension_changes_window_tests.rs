//! What the viewer sees when a plugin's author publishes a new build while the app runs: the
//! notice, the plugin's tile, and the count in the top bar.

use std::collections::HashMap;
use std::path::Path;
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use app_services::{ExtensionService, RepositoryService, SystemClock};
use core_model::{
    HomePage, LoadDetails, MainPageEntry, PlayableLinks, PluginListing, ProviderInfo, SearchPage,
};
use extension_api::{GatewayError, ProviderGateway};
use extension_repo::{digest_of_bytes, ExtensionInstaller, HttpFetcher, RepoError};
use slint::{ComponentHandle, Model};
use storage::{InstalledExtensionStore, RepositoryStore};

use super::*;
use crate::bridge::event_dispatch::drain_events;
use crate::bridge::extension_catalog::ExtensionsCatalog;
use crate::bridge::test_bridge::TestBridge;
use crate::request_tickets::RequestKind;
use crate::{PluginItem, PluginUpdateState, PluginUpdates};

const REPOSITORY: &str = "https://example-owner.test/repo.json";
const FILE_URL: &str = "https://example-owner.test/ExampleTube.cs3";
const LIST_URL: &str = "https://example-owner.test/plugins.json";
const SETTINGS_TAB: i32 = 4;

/// The site of `example-owner`: a list and the plugin's file, published one by one.
#[derive(Default)]
struct Site(Mutex<HashMap<String, Vec<u8>>>);

impl HttpFetcher for Site {
    fn get_bytes(&self, url: &str) -> Result<Vec<u8>, RepoError> {
        let files = self.0.lock().expect("files");
        files.get(url).cloned().ok_or_else(|| RepoError::Download {
            url: url.to_owned(),
            reason: "404".to_owned(),
        })
    }
}

fn file_of(version: i64) -> Vec<u8> {
    format!("PK v{version}").into_bytes()
}

fn entry(version: i64) -> PluginListing {
    PluginListing {
        name: "Example Tube".to_owned(),
        internal_name: "ExampleTube".to_owned(),
        url: FILE_URL.to_owned(),
        version,
        file_hash: Some(digest_of_bytes(&file_of(version)).to_hex()),
        tv_types: vec!["Movie".to_owned()],
        ..PluginListing::default()
    }
}

impl Site {
    fn put(&self, url: &str, bytes: Vec<u8>) {
        self.0.lock().expect("files").insert(url.to_owned(), bytes);
    }

    fn publish(&self, list: i64, file: i64) {
        let listed = serde_json::to_vec(&[entry(list)]).expect("a list");
        self.put(LIST_URL, listed);
        self.put(FILE_URL, file_of(file));
    }
}

/// A runtime in which every plugin file registers one provider.
struct OneProvider;

fn refused<T>() -> Result<T, GatewayError> {
    Err(GatewayError::Unavailable("not in this test".to_owned()))
}

impl ProviderGateway for OneProvider {
    fn load_extension(&self, _: &Path, _: bool) -> Result<Vec<ProviderInfo>, GatewayError> {
        Ok(vec![ProviderInfo {
            name: "Example Tube".to_owned(),
            ..ProviderInfo::default()
        }])
    }
    fn unload_extension(&self, _: &Path) -> Result<(), GatewayError> {
        Ok(())
    }
    fn search(&self, _: &str, _: &str, _: u32) -> Result<SearchPage, GatewayError> {
        refused()
    }
    fn main_page(
        &self,
        _: &str,
        _: u32,
        _: &MainPageEntry,
    ) -> Result<Option<HomePage>, GatewayError> {
        refused()
    }
    fn load(&self, _: &str, _: &str) -> Result<Option<LoadDetails>, GatewayError> {
        refused()
    }
    fn load_links(&self, _: &str, _: &str) -> Result<PlayableLinks, GatewayError> {
        refused()
    }
    fn extract(&self, _: &str, _: Option<&str>) -> Result<PlayableLinks, GatewayError> {
        refused()
    }
}

/// Settings > Plugins on screen, over a site whose list and file are at version 2.
fn plugins_page(label: &str) -> (TestBridge, Arc<Site>) {
    let site = Arc::new(Site::default());
    let manifest = format!(r#"{{"name":"Example","pluginLists":["{LIST_URL}"]}}"#);
    site.put(REPOSITORY, manifest.into_bytes());
    site.publish(2, 2);
    let mut bridge = TestBridge::new(label);
    let fetcher = || Arc::clone(&site) as Arc<dyn HttpFetcher>;
    let repositories = RepositoryService::new(
        fetcher(),
        RepositoryStore::new(Arc::clone(&bridge.database)),
        Arc::new(SystemClock),
    );
    repositories.add(REPOSITORY).expect("adds");
    let extensions = ExtensionService::new(
        Arc::new(OneProvider),
        ExtensionInstaller::new(fetcher(), bridge.extensions_dir()),
        InstalledExtensionStore::new(Arc::clone(&bridge.database)),
        Arc::new(SystemClock),
    );
    let services = Rc::get_mut(&mut bridge.ctx.services).expect("nobody else has them yet");
    services.repositories = repositories;
    services.extensions = extensions;
    bridge.ui.set_tab(SETTINGS_TAB);
    (bridge, site)
}

/// The same page with version 1 installed and version 2 offered.
fn outdated_page(label: &str) -> (TestBridge, Arc<Site>) {
    let (bridge, site) = plugins_page(label);
    let old = PluginListing {
        file_hash: None,
        ..entry(1)
    };
    bridge
        .ctx
        .services
        .extensions
        .install(&old, REPOSITORY)
        .expect("installs");
    show_list(&bridge);
    assert_eq!(tile(&bridge).latest, "v2");
    (bridge, site)
}

fn wait_until(bridge: &TestBridge, what: &str, is_true: impl Fn() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(20);
    while !is_true() {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(5));
        drain_events(&bridge.ctx, &bridge.ui);
    }
}

fn show_list(bridge: &TestBridge) {
    load_extensions_catalog(&bridge.ctx);
    wait_until(bridge, "the list", || !bridge.ui.get_plugins_loading());
}

/// Waits for a change to end and for the list shown after it; returns the notice.
fn notice_after_change(bridge: &TestBridge) -> String {
    wait_until(bridge, "the change", || {
        !bridge.ui.get_app_notice().is_empty() && !bridge.ui.get_plugins_loading()
    });
    bridge.ui.get_app_notice().to_string()
}

fn tile(bridge: &TestBridge) -> PluginItem {
    bridge.ui.get_plugins().row_data(0).expect("one plugin")
}

fn updates_told(bridge: &TestBridge) -> i32 {
    bridge.ui.global::<PluginUpdates>().get_count()
}

#[test]
fn update_to_a_build_published_since_shows_the_version_it_installed() {
    let (bridge, site) = outdated_page("update_newer_build");
    assert_eq!(updates_told(&bridge), 1);
    site.publish(3, 3);
    update_plugin(&bridge.ctx, "ExampleTube.cs3");
    assert_eq!(
        notice_after_change(&bridge),
        "Updated ExampleTube (v1 → v3)"
    );
    let tile = tile(&bridge);
    assert_eq!(tile.detail, "v3");
    assert_eq!(tile.update, PluginUpdateState::UpToDate);
    assert_eq!(tile.update_note, "");
    assert_eq!(updates_told(&bridge), 0);
}

#[test]
fn update_all_whose_file_still_differs_shows_the_new_entry_and_why() {
    let (bridge, site) = outdated_page("update_still_differs");
    site.publish(3, 4);
    update_all_plugins(&bridge.ctx);
    assert_eq!(
        notice_after_change(&bridge),
        "Updated 0 of 1 plugins. ExampleTube was not updated and stays at v1: the file in its \
         repository does not match the list yet. Its author has probably just published a new \
         version; try again in a few minutes"
    );
    let tile = tile(&bridge);
    assert_eq!(tile.update, PluginUpdateState::Outdated);
    assert_eq!(tile.latest, "v3", "the list read again");
    assert_eq!(
        tile.update_note,
        "New version not ready yet — kept v1, try again in a few minutes"
    );
    assert_eq!(updates_told(&bridge), 1);
}

#[test]
fn install_as_trusted_of_another_file_asks_to_press_again() {
    let (bridge, site) = plugins_page("trusted_other_file");
    show_list(&bridge);
    let agreed = bridge.ctx.session.borrow().available[0].clone();
    site.publish(3, 3);
    install_plugin_trusted(&bridge.ctx, agreed);
    assert_eq!(
        notice_after_change(&bridge),
        "Example Tube could not be installed: its author has published another file since the \
         warning. The list is up to date now; press Install again"
    );
    assert_eq!(bridge.ui.get_plugins().row_count(), 0);
    assert_eq!(bridge.ctx.session.borrow().available[0].plugin.version, 3);
    bridge.ctx.session.borrow().repository_discovery.stop();
}

/// Two looks at the list are under way, and the one begun first comes in last.
#[test]
fn a_late_look_at_the_list_does_not_replace_a_newer_one() {
    let (bridge, _site) = plugins_page("late_list");
    let catalog = |version| {
        Box::new(ExtensionsCatalog {
            plugins: vec![PluginHit {
                repository_url: REPOSITORY.to_owned(),
                repository_name: "Example".to_owned(),
                repository_icon_url: None,
                plugin: entry(version),
            }],
            ..ExtensionsCatalog::default()
        })
    };
    let first = bridge.ctx.issue_ticket(RequestKind::ExtensionsCatalog);
    let second = bridge.ctx.issue_ticket(RequestKind::ExtensionsCatalog);
    let sender = bridge.ctx.sender();
    sender.send(UiEvent::ExtensionsLoaded(second, catalog(3)));
    sender.send(UiEvent::ExtensionsLoaded(first, catalog(2)));
    drain_events(&bridge.ctx, &bridge.ui);
    assert_eq!(bridge.ctx.session.borrow().available[0].plugin.version, 3);
}
