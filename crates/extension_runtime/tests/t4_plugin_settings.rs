//! T4: plugin settings with the real sidecar and a real media-server plugin (docs/PLUGIN_SETTINGS.md).
//! It does nothing until it has a server address; on Android the viewer types it into the
//! plugin's own (Compose) settings screen, which the desktop runtime cannot show.
//!
//! Needs the built sidecar and the real plugin, so it is ignored by default. Its names come from the
//! environment, never from this file (RULES.md, "No plugin or repository names"; docs/LOCAL_DATA.md):
//! `CS_SIDECAR_HOME=... CS_SIDECAR_JAVA_HOME=... CS_TEST_HOMEMEDIA_CS3=...\HomeMedia_10.cs3
//!  CS_TEST_HOMEMEDIA_PROVIDER=<its provider name> CS_TEST_HOMEMEDIA_PREFS=<its settings prefix>
//!  cargo test -p extension_runtime --test t4_plugin_settings -- --ignored --nocapture`
#![allow(
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    clippy::print_stdout
)] // test code

use std::fs;
use std::path::{Path, PathBuf};

use core_model::PluginSettingChange;
use extension_api::ProviderGateway;
use extension_runtime::{RpcProviderGateway, SidecarLaunchConfig, SidecarProcessTransport};

fn real(variable: &str) -> String {
    std::env::var(variable).unwrap_or_else(|_| panic!("{variable} must be set (see file header)"))
}

/// An app data folder laid out like the product's: `<app>/extensions` and `<app>/sidecar`.
fn app_folder() -> (PathBuf, PathBuf) {
    let app = std::env::temp_dir().join(format!("cs_t4_plugin_settings_{}", std::process::id()));
    let _ = fs::remove_dir_all(&app);
    let source = PathBuf::from(real("CS_TEST_HOMEMEDIA_CS3"));
    let extensions = app.join("extensions");
    fs::create_dir_all(&extensions).expect("extensions folder");
    let plugin = extensions.join(source.file_name().expect("a file name"));
    fs::copy(&source, &plugin).expect("copy the plugin");
    (app, plugin)
}

fn start(app: &Path) -> RpcProviderGateway<SidecarProcessTransport> {
    let config = SidecarLaunchConfig::from_environment()
        .expect("CS_SIDECAR_HOME must be set")
        .with_data_dir(&app.join("sidecar"))
        .without_os_fs_sandbox();
    RpcProviderGateway::new(SidecarProcessTransport::new(config))
}

fn search_error(gateway: &impl ProviderGateway) -> String {
    match gateway.search(&real("CS_TEST_HOMEMEDIA_PROVIDER"), "test", 1) {
        Ok(page) => format!("answered with {} items", page.items.len()),
        Err(error) => error.to_string(),
    }
}

const ADDRESS: &str = "https://media.invalid:8096";

fn change(key: &str, value: &str) -> PluginSettingChange {
    PluginSettingChange {
        file: real("CS_TEST_HOMEMEDIA_PREFS"),
        key: key.into(),
        value: Some(value.into()),
    }
}

/// The scan lists the plugin's four values before the plugin has read them.
fn check_listing(gateway: &impl ProviderGateway, plugin: &Path) {
    let settings = gateway.plugin_settings(plugin).expect("lists settings");
    let keys: Vec<(&str, &str)> = settings
        .iter()
        .map(|s| (s.file.as_str(), s.key.as_str()))
        .collect();
    println!("listed: {keys:?}");
    let prefs = real("CS_TEST_HOMEMEDIA_PREFS");
    for key in ["url", "username", "password", "apiKey"] {
        assert!(
            keys.contains(&(prefs.as_str(), key)),
            "{key} missing from {keys:?}"
        );
    }
}

/// The app stops the worker right after a save (reload, parking): the value must be on disk.
fn check_saved_after_restart(app: &Path, plugin: &Path) {
    let restarted = start(app);
    restarted
        .load_extension(plugin, false)
        .expect("loads again");
    let url = restarted
        .plugin_settings(plugin)
        .expect("lists again")
        .into_iter()
        .find(|s| s.key == "url")
        .and_then(|s| s.value);
    assert_eq!(
        url.as_deref(),
        Some(ADDRESS),
        "the saved address survived a restart"
    );
    restarted.shutdown();
}

#[test]
#[ignore = "needs the built sidecar and the real plugin (see file header)"]
fn homemedia_lists_its_settings_and_reads_a_saved_server_address() {
    let (app, plugin) = app_folder();
    let gateway = start(&app);
    let providers = gateway
        .load_extension(&plugin, false)
        .expect("the plugin loads");
    let provider = real("CS_TEST_HOMEMEDIA_PROVIDER");
    assert!(
        providers.iter().any(|p| p.name == provider),
        "providers were {providers:?}"
    );
    let before = search_error(&gateway);
    println!("before: {before}");
    assert!(
        before.contains("server URL is not configured"),
        "before saving: {before}"
    );
    check_listing(&gateway, &plugin);

    let changes = [change("url", ADDRESS), change("username", "viewer")];
    gateway
        .save_plugin_settings(&plugin, &changes)
        .expect("saves");
    let unknown = PluginSettingChange {
        file: "Other_".into(),
        ..change("url", "x")
    };
    assert!(
        gateway.save_plugin_settings(&plugin, &[unknown]).is_err(),
        "an unlisted key is refused"
    );
    let after = search_error(&gateway);
    println!("after: {after}");
    assert!(
        !after.contains("not configured"),
        "the plugin did not read the address: {after}"
    );

    gateway.shutdown();
    check_saved_after_restart(&app, &plugin);
    let _ = fs::remove_dir_all(&app);
}
