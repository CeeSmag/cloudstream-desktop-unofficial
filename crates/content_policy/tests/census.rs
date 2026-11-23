//! The rule against every listing of 39 real repositories (767 plugins, captured Nov 2026 into
//! `fixtures/listing_census.json`). Totals are pinned so a change of rule shows its effect in review:
//! if one moves, check the plugins that moved and update the numbers on purpose.
#![allow(clippy::expect_used, clippy::indexing_slicing)] // test code: failing fast is the point

use content_policy::{Allowed, ContentPolicy, PluginFacts, Verdict};
use serde_json::Value;

struct Row {
    repository_url: String,
    internal_name: String,
    tv_types: Vec<String>,
}

fn census() -> Vec<Row> {
    let parsed: Value =
        serde_json::from_str(include_str!("fixtures/listing_census.json")).expect("census is JSON");
    let text = |row: &Value, key: &str| row[key].as_str().unwrap_or_default().to_owned();
    parsed
        .as_array()
        .expect("census is an array")
        .iter()
        .map(|row| Row {
            repository_url: text(row, "repositoryUrl"),
            internal_name: text(row, "internalName"),
            tv_types: row["tvTypes"]
                .as_array()
                .map(|types| {
                    types
                        .iter()
                        .filter_map(|t| t.as_str().map(str::to_owned))
                        .collect()
                })
                .unwrap_or_default(),
        })
        .collect()
}

fn verdicts() -> Vec<(Row, Verdict)> {
    let policy = ContentPolicy::standard();
    census()
        .into_iter()
        .map(|row| {
            let verdict = policy.judge(&PluginFacts {
                repository_url: &row.repository_url,
                internal_name: &row.internal_name,
                declared_types: &row.tv_types,
            });
            (row, verdict)
        })
        .collect()
}

fn names(all: &[(Row, Verdict)], keep: impl Fn(&Verdict) -> bool) -> Vec<String> {
    let mut names: Vec<String> = all
        .iter()
        .filter(|(_, verdict)| keep(verdict))
        .map(|(row, _)| row.internal_name.clone())
        .collect();
    names.sort();
    names.dedup();
    names
}

#[test]
fn totals_are_pinned() {
    let all = verdicts();
    assert_eq!(all.len(), 767);
    assert_eq!(all.iter().filter(|(_, v)| v.is_video()).count(), 732);
    assert_eq!(
        all.iter()
            .filter(|(_, v)| matches!(v, Verdict::Video(Allowed::Reviewed(_))))
            .count(),
        16,
        "every reviewed entry matches its plugin in the census"
    );
}

#[test]
fn exactly_games_audio_and_tools_are_refused() {
    let refused = names(&verdicts(), |v| !v.is_video());
    let expected = [
        // Games (example-owner/example-games)
        "example_plugin_212",
        "example_plugin_115",
        "example_plugin_244",
        "Contra",
        "example_plugin_214",
        "ExampleGame",
        "example_plugin_311",
        "example_plugin_488",
        "example_plugin_321",
        "example_plugin_187",
        "example_plugin_222",
        "example_plugin_097",
        "example_plugin_405",
        "example_plugin_509",
        "example_plugin_605",
        "example_plugin_165",
        "example_plugin_333",
        "example_plugin_339",
        "example_plugin_196",
        "example_plugin_343",
        "example_plugin_701",
        // Audio
        "example_plugin_123",
        "example_plugin_093",
        "example_plugin_074",
        "example_plugin_420",
        // Tools and app features
        "example_plugin_141",
        "example_plugin_102",
        "example_plugin_336",
        "example_plugin_340",
        "SyncProvider",
        "example_plugin_341",
        "example_plugin_667",
        "example_plugin_353",
        "Wrapped",
    ];
    let mut expected = expected.map(str::to_owned).to_vec();
    expected.sort();
    assert_eq!(refused, expected);
}

#[test]
fn video_plugins_with_odd_labels_and_reviewed_sites_are_kept() {
    let all = verdicts();
    let video = names(&all, Verdict::is_video);
    for name in [
        "example_plugin_226",
        "example_plugin_523",
        "example_plugin_302",
        "AnimeSiteC",
        "example_plugin_633",
        "example_plugin_603", // odd labels
        "VideoShare",
        "CreatorVideos",
        "example_plugin_025",
        "ArchiveVideoProvider",
        "example_plugin_070",
        "example_plugin_250",
        "example_plugin_253",
        "example_plugin_706",
        "example_plugin_054",
        "AggregatorProvider", // reviewed
    ] {
        assert!(video.contains(&name.to_owned()), "{name} must be kept");
    }
}

#[test]
fn every_reviewed_entry_is_found_in_the_census() {
    let all = verdicts();
    for entry in content_policy::REVIEWED {
        let found = all.iter().any(|(row, verdict)| {
            row.internal_name == entry.internal_name
                && matches!(verdict, Verdict::Video(Allowed::Reviewed(why)) if *why == entry.reason)
        });
        assert!(found, "{entry:?} matches no census listing");
    }
}
