use app_services::{InstalledStatus, PluginHit, Support};
use core_model::{InstalledExtension, PluginListing};

use super::filter_installed;
use crate::plugin_filter::{PluginQuery, PluginSort};

fn status(name: &str, installed_at_ms: i64) -> InstalledStatus {
    InstalledStatus {
        extension: InstalledExtension {
            file_name: format!("{name}.cs3"),
            internal_name: name.to_owned(),
            installed_at_ms,
            ..InstalledExtension::default()
        },
        support: Support::Supported,
    }
}

fn listed(name: &str, language: &str, size: u64) -> PluginHit {
    PluginHit {
        repository_url: "https://repo.test/repo.json".into(),
        repository_name: "Example Repo".into(),
        repository_icon_url: None,
        plugin: PluginListing {
            name: name.to_owned(),
            internal_name: name.to_owned(),
            language: Some(language.to_owned()),
            file_size: Some(size),
            description: Some(format!("{name} for films")),
            ..PluginListing::default()
        },
    }
}

fn installed() -> Vec<InstalledStatus> {
    vec![
        status("SampleCine", 30),
        status("ExampleTube", 10),
        status("OldPlugin", 20),
    ]
}

fn catalog() -> Vec<PluginHit> {
    vec![
        listed("ExampleTube", "en", 900),
        listed("SampleCine", "hi", 100),
        listed("NotInstalled", "en", 999),
    ]
}

fn shown(query: &PluginQuery) -> Vec<String> {
    filter_installed(&installed(), &catalog(), query)
}

#[test]
fn filter_installed_orders_by_name_size_or_date() {
    let by = |sort| {
        shown(&PluginQuery {
            sort,
            ..PluginQuery::default()
        })
    };
    let (tube, cine, old) = ("ExampleTube.cs3", "SampleCine.cs3", "OldPlugin.cs3");
    assert_eq!(by(PluginSort::Name), [tube, old, cine]);
    assert_eq!(
        by(PluginSort::Size),
        [tube, cine, old],
        "the size is the listing's; unknown comes last"
    );
    assert_eq!(by(PluginSort::DateAdded), [cine, old, tube]);
}

#[test]
fn filter_installed_searches_the_name_and_what_the_listing_says() {
    let find = |text: &str| {
        shown(&PluginQuery {
            text: text.into(),
            ..PluginQuery::default()
        })
    };
    assert_eq!(find("cine"), ["SampleCine.cs3"]);
    assert_eq!(find("films example"), ["ExampleTube.cs3", "SampleCine.cs3"]);
    assert_eq!(
        find("oldpl"),
        ["OldPlugin.cs3"],
        "found without any listing"
    );
    assert!(
        find("notinstalled").is_empty(),
        "only installed ones are listed"
    );
}

#[test]
fn filter_installed_keeps_one_language() {
    let hindi = PluginQuery {
        language: "hi".into(),
        ..PluginQuery::default()
    };
    assert_eq!(shown(&hindi), ["SampleCine.cs3"]);
}

#[test]
fn filter_installed_shows_everything_without_a_catalog() {
    assert_eq!(
        filter_installed(&installed(), &[], &PluginQuery::default()).len(),
        3
    );
}
