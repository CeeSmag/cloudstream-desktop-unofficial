//! The Plugins and Repositories lists on a real (headless) window: every order the drop-downs offer
//! is known, and one search serves the installed plugins and those to install.

use app_services::{InstalledStatus, PluginHit, Support};
use core_model::{InstalledExtension, PluginListing};
use slint::{ComponentHandle, Model};

use super::{show_available, show_installed, sort_of, wire_plugin_list, InstalledPlugins, PAGE};
use crate::bridge::repo_list::repo_sort_of;
use crate::bridge::test_bridge::TestBridge;
use crate::plugin_filter::PluginSort;
use crate::plugin_rows::plugin_rows;
use crate::repository_filter::RepositorySort;
use crate::{PluginList, RepoDetail, RepoList};

fn hit(name: &str) -> PluginHit {
    PluginHit {
        repository_url: "https://repo.test/repo.json".into(),
        repository_name: "Example Repo".into(),
        repository_icon_url: None,
        plugin: PluginListing {
            name: name.to_owned(),
            internal_name: name.to_owned(),
            version: 1,
            ..PluginListing::default()
        },
    }
}

/// `SampleCine` and `ExampleTube` are installed; the catalog offers them and two more.
fn fill(bridge: &TestBridge) {
    let statuses: Vec<InstalledStatus> = ["SampleCine", "ExampleTube"]
        .map(|name| InstalledStatus {
            extension: InstalledExtension {
                file_name: format!("{name}.cs3"),
                internal_name: name.to_owned(),
                version: 1,
                ..InstalledExtension::default()
            },
            support: Support::Supported,
        })
        .to_vec();
    let available = vec![
        hit("SampleCine"),
        hit("ExampleTube"),
        hit("SampleLive"),
        hit("Other"),
    ];
    let mut session = bridge.ctx.session.borrow_mut();
    session.installed = InstalledPlugins {
        rows: plugin_rows(&statuses, &std::collections::HashMap::new(), &available),
        statuses,
    };
    session.installed_times = [("SampleCine".to_owned(), 1), ("ExampleTube".to_owned(), 2)].into();
    session.available = available;
    session.plugin_page = PAGE;
}

#[test]
fn every_order_the_drop_downs_offer_is_known() {
    let bridge = TestBridge::new("list_orders");
    let plugin_orders = |labels: slint::ModelRc<slint::SharedString>| {
        labels
            .iter()
            .map(|label| sort_of(&label))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        plugin_orders(bridge.ui.global::<PluginList>().get_sorts()),
        [
            PluginSort::Size,
            PluginSort::Name,
            PluginSort::Language,
            PluginSort::Repository,
            PluginSort::DateAdded
        ]
    );
    assert_eq!(
        plugin_orders(bridge.ui.global::<RepoDetail>().get_sorts()),
        [
            PluginSort::Name,
            PluginSort::Size,
            PluginSort::Language,
            PluginSort::DateAdded
        ]
    );
    let repositories: Vec<_> = bridge
        .ui
        .global::<RepoList>()
        .get_sorts()
        .iter()
        .map(|label| repo_sort_of(&label))
        .collect();
    assert_eq!(
        repositories,
        [
            RepositorySort::DateAdded,
            RepositorySort::Name,
            RepositorySort::MostPlugins
        ]
    );
}

#[test]
fn one_search_narrows_the_installed_plugins_and_those_to_install() {
    let bridge = TestBridge::new("plugins_search");
    wire_plugin_list(&bridge.ctx, &bridge.ui);
    fill(&bridge);
    show_installed(&bridge.ctx);
    show_available(&bridge.ctx);
    let list = bridge.ui.global::<PluginList>();
    let names = || {
        let installed: Vec<String> = bridge
            .ui
            .get_plugins()
            .iter()
            .map(|row| row.name.to_string())
            .collect();
        let offered: Vec<String> = bridge
            .ui
            .get_available_plugins()
            .iter()
            .map(|row| row.name.to_string())
            .collect();
        (installed, offered)
    };
    let owned = |names: &[&str]| names.iter().map(|n| (*n).to_owned()).collect::<Vec<_>>();
    assert_eq!(
        names(),
        (
            owned(&["ExampleTube", "SampleCine"]),
            owned(&["Other", "SampleLive"])
        ),
        "an installed plugin is not offered again"
    );
    assert_eq!(list.get_installed_total(), 2);
    assert_eq!(list.get_installed_text(), "2");

    list.set_search("sample".into());
    list.invoke_changed();
    assert_eq!(names(), (owned(&["SampleCine"]), owned(&["SampleLive"])));
    assert_eq!(list.get_installed_text(), "1 of 2");
    assert_eq!(list.get_available_text(), "1 of 2");
    assert_eq!(list.get_installed_total(), 2, "the menu counts them all");
}
