use super::*;
use core_model::PluginListing;

const REPOSITORY: &str =
    "https://raw.githubusercontent.com/example-owner/example-videos/builds/repo.json";

fn installed(internal_name: &str, version: i64) -> InstalledExtension {
    InstalledExtension {
        file_name: format!("{internal_name}.cs3"),
        internal_name: internal_name.to_owned(),
        repository_url: Some(REPOSITORY.to_owned()),
        version,
        ..InstalledExtension::default()
    }
}

fn hit(repository_url: &str, internal_name: &str, version: i64) -> PluginHit {
    PluginHit {
        repository_url: repository_url.to_owned(),
        repository_name: "Example videos".to_owned(),
        repository_icon_url: None,
        plugin: PluginListing {
            internal_name: internal_name.to_owned(),
            name: internal_name.to_owned(),
            version,
            status: Some(1),
            ..PluginListing::default()
        },
    }
}

fn latest_of(update: &PluginUpdate) -> Option<i64> {
    match update {
        PluginUpdate::Outdated { latest, .. } => Some(*latest),
        _ => None,
    }
}

#[test]
fn plugin_update_newer_listing_returns_outdated() {
    let update = plugin_update(
        &installed("SampleLive", 3),
        &[hit(REPOSITORY, "SampleLive", 4)],
    );
    assert_eq!(latest_of(&update), Some(4));
}

#[test]
fn plugin_update_same_or_older_listing_returns_up_to_date() {
    for listed in [3, 2] {
        let update = plugin_update(
            &installed("SampleLive", 3),
            &[hit(REPOSITORY, "SampleLive", listed)],
        );
        assert_eq!(update, PluginUpdate::UpToDate, "listing v{listed}");
    }
}

#[test]
fn plugin_update_always_update_version_returns_outdated() {
    let update = plugin_update(
        &installed("SampleLive", 7),
        &[hit(REPOSITORY, "SampleLive", ALWAYS_UPDATE_VERSION)],
    );
    assert_eq!(latest_of(&update), Some(ALWAYS_UPDATE_VERSION));
}

#[test]
fn plugin_update_other_spelling_of_the_repository_still_matches() {
    let jsdelivr = "https://cdn.jsdelivr.net/gh/example-owner/example-videos@builds/repo.json";
    let update = plugin_update(
        &installed("SampleLive", 1),
        &[hit(jsdelivr, "SampleLive", 2)],
    );
    assert_eq!(latest_of(&update), Some(2));
}

#[test]
fn plugin_update_same_name_in_another_repository_returns_unknown() {
    let other = "https://raw.githubusercontent.com/other-owner/other-videos/builds/repo.json";
    let update = plugin_update(&installed("SampleLive", 1), &[hit(other, "SampleLive", 9)]);
    assert_eq!(update, PluginUpdate::Unknown);
}

#[test]
fn plugin_update_down_listing_is_not_offered() {
    let mut down = hit(REPOSITORY, "SampleLive", 9);
    down.plugin.status = Some(STATUS_DOWN);
    let update = plugin_update(&installed("SampleLive", 1), &[down]);
    assert_eq!(update, PluginUpdate::UpToDate);
}

#[test]
fn plugin_update_without_repository_or_listing_returns_unknown() {
    let mut local = installed("SampleLive", 1);
    local.repository_url = None;
    assert_eq!(
        plugin_update(&local, &[hit(REPOSITORY, "SampleLive", 2)]),
        PluginUpdate::Unknown
    );
    assert_eq!(
        plugin_update(&installed("SampleLive", 1), &[]),
        PluginUpdate::Unknown
    );
}

#[test]
fn outdated_plugins_counts_only_the_outdated_ones() {
    let list = [
        installed("SampleLive", 1),
        installed("SampleCine", 5),
        installed("ExampleTube", 1),
    ];
    let catalog = [
        hit(REPOSITORY, "SampleLive", 2),
        hit(REPOSITORY, "SampleCine", 5),
    ];
    let outdated = outdated_plugins(&list, &catalog);
    let names: Vec<&str> = outdated
        .iter()
        .map(|(extension, _)| extension.internal_name.as_str())
        .collect();
    assert_eq!(names, ["SampleLive"]);
}

/// The launch check's catalog can arrive after an update finished: the count follows the record
/// as it is now, so the plugin just updated is not reported again.
#[test]
fn outdated_plugins_late_catalog_after_update_reports_nothing() {
    let catalog_read_before_update = [hit(REPOSITORY, "SampleLive", 4)];
    let record_after_update = [installed("SampleLive", 4)];
    assert!(outdated_plugins(&record_after_update, &catalog_read_before_update).is_empty());
}
