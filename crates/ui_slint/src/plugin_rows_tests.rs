use std::collections::HashMap;

use super::*;

#[test]
fn plugin_rows_show_the_version_and_the_trust_switch() {
    let ext = core_model::InstalledExtension {
        file_name: "Good.cs3".to_owned(),
        internal_name: "Good".to_owned(),
        version: 7,
        trusted: true,
        ..core_model::InstalledExtension::default()
    };
    let status = app_services::InstalledStatus {
        extension: ext,
        support: app_services::Support::Supported,
    };
    let [row] = plugin_rows(&[status], &HashMap::new(), &[])
        .rows
        .try_into()
        .expect("one");
    assert_eq!(
        (
            row.name.as_str(),
            row.detail.as_str(),
            row.file_name.as_str()
        ),
        ("Good", "v7", "Good.cs3")
    );
    assert!(row.trusted);
    assert!(row.supported);
    assert!(row.note.is_empty());
}

#[test]
fn plugin_rows_show_the_catalog_language_and_the_icon_address() {
    let status = app_services::InstalledStatus {
        extension: core_model::InstalledExtension {
            internal_name: "ExampleTube".to_owned(),
            version: 3,
            icon_url: Some("https://img.test/icon.png?s=%size%".to_owned()),
            ..core_model::InstalledExtension::default()
        },
        support: app_services::Support::Supported,
    };
    let languages = HashMap::from([("ExampleTube".to_owned(), "hi".to_owned())]);
    let [row] = plugin_rows(&[status], &languages, &[])
        .rows
        .try_into()
        .expect("one");
    assert_eq!(row.detail.as_str(), "v3 · 🇮🇳\u{a0}Hindi");
    assert_eq!(row.icon_url.as_str(), "https://img.test/icon.png?s=128");
    assert!(!row.has_icon, "the picture arrives later");
}

#[test]
fn a_plugin_that_is_not_video_says_why_and_one_not_judged_yet_shows_as_usual() {
    let status = |name: &str, support| app_services::InstalledStatus {
        extension: core_model::InstalledExtension {
            internal_name: name.to_owned(),
            file_name: format!("{name}.cs3"),
            ..core_model::InstalledExtension::default()
        },
        support,
    };
    let shown = plugin_rows(
        &[
            status(
                "ExampleGame",
                app_services::Support::NotVideo("not a video plugin (it declares Others)".into()),
            ),
            status("Old", app_services::Support::Unknown),
        ],
        &HashMap::new(),
        &[],
    )
    .rows;
    assert!(!shown[0].supported);
    assert_eq!(
        shown[0].note.as_str(),
        "Not loaded: not a video plugin (it declares Others). You can remove it."
    );
    assert!(
        shown[1].supported,
        "not judged yet: it loads, so it is shown as usual"
    );
}

#[test]
fn a_plugin_whose_file_matches_no_version_needs_reinstalling_and_offers_no_update() {
    let status = app_services::InstalledStatus {
        extension: core_model::InstalledExtension {
            internal_name: "SampleLive".to_owned(),
            file_name: "SampleLive.cs3".to_owned(),
            ..core_model::InstalledExtension::default()
        },
        support: app_services::Support::NeedsReinstall(
            "its file matches no version the app recorded".into(),
        ),
    };
    let shown = plugin_rows(&[status], &HashMap::new(), &[]).rows;
    assert!(!shown[0].supported, "only Remove is offered");
    assert!(shown[0].needs_reinstall);
    assert_eq!(
        shown[0].note.as_str(),
        "Needs reinstalling: its file matches no version the app recorded. Remove it, then \
         install it again."
    );
}

const REPOSITORY: &str = "https://plugins.example.test/repo.json";

fn installed(
    name: &str,
    version: i64,
    support: app_services::Support,
) -> app_services::InstalledStatus {
    app_services::InstalledStatus {
        extension: core_model::InstalledExtension {
            file_name: format!("{name}.cs3"),
            internal_name: name.to_owned(),
            repository_url: Some(REPOSITORY.to_owned()),
            version,
            ..core_model::InstalledExtension::default()
        },
        support,
    }
}

fn offered(name: &str, version: i64) -> app_services::PluginHit {
    app_services::PluginHit {
        repository_url: REPOSITORY.to_owned(),
        repository_name: "Example".to_owned(),
        repository_icon_url: None,
        plugin: core_model::PluginListing {
            internal_name: name.to_owned(),
            version,
            ..core_model::PluginListing::default()
        },
    }
}

#[test]
fn plugin_rows_outdated_plugin_is_marked_and_listed_first() {
    let list = [
        installed("SampleCine", 5, app_services::Support::Supported),
        installed("SampleLive", 3, app_services::Support::Supported),
    ];
    let catalog = [offered("SampleCine", 5), offered("SampleLive", 4)];
    let shown = plugin_rows(&list, &HashMap::new(), &catalog);
    assert_eq!(shown.outdated, 1);
    let rows = shown.rows;
    let order: Vec<(&str, PluginUpdateState, &str)> = rows
        .iter()
        .map(|row| (row.name.as_str(), row.update, row.latest.as_str()))
        .collect();
    assert_eq!(
        order,
        [
            ("SampleLive", PluginUpdateState::Outdated, "v4"),
            ("SampleCine", PluginUpdateState::UpToDate, ""),
        ]
    );
}

#[test]
fn plugin_rows_without_a_catalog_marks_nothing() {
    let list = [installed("SampleLive", 3, app_services::Support::Supported)];
    let shown = plugin_rows(&list, &HashMap::new(), &[]);
    assert_eq!(shown.outdated, 0);
    assert_eq!(shown.rows[0].update, PluginUpdateState::Unknown);
}

#[test]
fn plugin_rows_plugin_that_is_not_video_is_never_offered_an_update() {
    let list = [installed(
        "ExampleGame",
        1,
        app_services::Support::NotVideo("not a video plugin".into()),
    )];
    let shown = plugin_rows(&list, &HashMap::new(), &[offered("ExampleGame", 9)]);
    assert_eq!(shown.outdated, 0);
    assert_eq!(shown.rows[0].update, PluginUpdateState::Unknown);
}

#[test]
fn plugin_rows_always_update_listing_shows_latest() {
    let list = [installed("SampleLive", 3, app_services::Support::Supported)];
    let catalog = [offered("SampleLive", app_services::ALWAYS_UPDATE_VERSION)];
    let row = plugin_rows(&list, &HashMap::new(), &catalog).rows[0].clone();
    assert_eq!(
        (row.update, row.latest.as_str()),
        (PluginUpdateState::Outdated, "latest")
    );
}

#[test]
fn plugin_rows_with_extras_projects_rollback_version_and_failure_note() {
    let list = [installed("SampleLive", 7, app_services::Support::Supported)];
    let mut rollbacks = HashMap::new();
    rollbacks.insert("SampleLive.cs3".to_owned(), 6);
    let mut notes = HashMap::new();
    notes.insert(
        "SampleLive.cs3".to_owned(),
        "Update to v8 failed — kept v7".to_owned(),
    );
    let extras = PluginRowExtras {
        rollback_versions: Some(&rollbacks),
        failure_notes: Some(&notes),
        without_settings: None,
    };
    let row = plugin_rows_with_extras(&list, &HashMap::new(), &[], &extras).rows[0].clone();
    assert_eq!(row.rollback_version.as_str(), "v6");
    assert_eq!(row.update_note.as_str(), "Update to v8 failed — kept v7");
}

#[test]
fn arranged_follows_the_search_but_keeps_outdated_plugins_first() {
    let supported = app_services::Support::Supported;
    let list = [
        installed("Alpha", 1, supported.clone()),
        installed("Beta", 1, supported.clone()),
        installed("Gamma", 1, supported),
    ];
    let shown = plugin_rows(&list, &HashMap::new(), &[offered("Beta", 2)]);
    let order = ["Gamma.cs3", "Alpha.cs3", "Beta.cs3", "Gone.cs3"].map(str::to_owned);
    let names: Vec<_> = shown
        .arranged(&order)
        .into_iter()
        .map(|row| row.file_name.to_string())
        .collect();
    assert_eq!(names, ["Beta.cs3", "Gamma.cs3", "Alpha.cs3"]);
}

#[test]
fn plugin_rows_show_the_name_of_the_listing_or_the_internal_one() {
    let list = [
        installed("SampleLive", 1, app_services::Support::Supported),
        installed("Unlisted", 1, app_services::Support::Supported),
    ];
    let mut listing = offered("SampleLive", 1);
    listing.plugin.name = "Sample Live".to_owned();
    let names: Vec<_> = plugin_rows(&list, &HashMap::new(), &[listing])
        .rows
        .into_iter()
        .map(|row| row.name.to_string())
        .collect();
    assert_eq!(names, ["Sample Live", "Unlisted"]);
}

#[test]
fn only_plugins_with_settings_of_their_own_offer_them() {
    let status = |file: &str, support| app_services::InstalledStatus {
        extension: core_model::InstalledExtension {
            file_name: file.to_owned(),
            ..core_model::InstalledExtension::default()
        },
        support,
    };
    let list = [
        status("Rich.cs3", app_services::Support::Supported),
        status("Plain.cs3", app_services::Support::Supported),
        status(
            "Game.cs3",
            app_services::Support::NotVideo("it is a game".to_owned()),
        ),
    ];
    let plain = std::collections::HashSet::from(["Plain.cs3".to_owned()]);
    let extras = PluginRowExtras {
        without_settings: Some(&plain),
        ..PluginRowExtras::default()
    };
    let shown = plugin_rows_with_extras(&list, &HashMap::new(), &[], &extras);
    let offered: Vec<bool> = shown.rows.iter().map(|row| row.has_settings).collect();
    assert_eq!(offered, [true, false, false]);
}
