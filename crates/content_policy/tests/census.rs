//! The rule against every listing of real repositories, with pinned verdicts, so a change of rule
//! shows its effect in review: if a total moves, check the plugins that moved and update the
//! numbers on purpose.
//!
//! The listings name real plugins and repositories, so they are not in the repository (RULES.md,
//! "No plugin or repository names"): they live in the gitignored
//! `local_data/content_policy/census.json` (`{"expected": {"total", "video", "reviewed",
//! "refused": [names], "kept": [names]}, "listings": [{"repositoryUrl", "internalName",
//! "tvTypes"}]}`, see `docs/LOCAL_DATA.md`). Without that file (CI, a fresh clone) every test here
//! passes without checking anything and says so.
#![allow(clippy::expect_used, clippy::indexing_slicing, clippy::print_stderr)] // test code: failing fast is the point; a skip says so

use std::path::PathBuf;

use content_policy::{reviewed_key, Allowed, ContentPolicy, PluginFacts, Verdict};
use serde_json::Value;

struct Row {
    repository_url: String,
    internal_name: String,
    tv_types: Vec<String>,
}

struct Census {
    expected: Value,
    rows: Vec<Row>,
}

fn census_file() -> PathBuf {
    std::env::var_os("CS_LOCAL_DATA")
        .map_or_else(
            || PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../local_data"),
            PathBuf::from,
        )
        .join("content_policy/census.json")
}

fn strings(value: &Value) -> Vec<String> {
    value
        .as_array()
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item.as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default()
}

/// The local census, or `None` (with a note) when this PC has none.
fn census() -> Option<Census> {
    let path = census_file();
    let Ok(text) = std::fs::read_to_string(&path) else {
        eprintln!("census skipped: {} is not on this PC", path.display());
        return None;
    };
    let parsed: Value = serde_json::from_str(&text).expect("census is JSON");
    let text = |row: &Value, key: &str| row[key].as_str().unwrap_or_default().to_owned();
    let rows = parsed["listings"]
        .as_array()
        .expect("census has listings")
        .iter()
        .map(|row| Row {
            repository_url: text(row, "repositoryUrl"),
            internal_name: text(row, "internalName"),
            tv_types: strings(&row["tvTypes"]),
        })
        .collect();
    Some(Census {
        expected: parsed["expected"].clone(),
        rows,
    })
}

fn verdicts(rows: Vec<Row>) -> Vec<(Row, Verdict)> {
    let policy = ContentPolicy::standard();
    rows.into_iter()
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

fn count(value: &Value) -> usize {
    value
        .as_u64()
        .and_then(|n| usize::try_from(n).ok())
        .expect("a count")
}

#[test]
fn totals_are_pinned() {
    let Some(census) = census() else { return };
    let all = verdicts(census.rows);
    assert_eq!(all.len(), count(&census.expected["total"]));
    assert_eq!(
        all.iter().filter(|(_, v)| v.is_video()).count(),
        count(&census.expected["video"])
    );
    assert_eq!(
        all.iter()
            .filter(|(_, v)| matches!(v, Verdict::Video(Allowed::Reviewed(_))))
            .count(),
        count(&census.expected["reviewed"]),
        "every reviewed entry matches its plugin in the census"
    );
}

#[test]
fn exactly_the_pinned_plugins_are_refused() {
    let Some(census) = census() else { return };
    let refused = names(&verdicts(census.rows), |v| !v.is_video());
    let mut expected = strings(&census.expected["refused"]);
    expected.sort();
    assert_eq!(refused, expected);
}

#[test]
fn the_pinned_video_plugins_are_kept() {
    let Some(census) = census() else { return };
    let video = names(&verdicts(census.rows), Verdict::is_video);
    for name in strings(&census.expected["kept"]) {
        assert!(video.contains(&name), "{name} must be kept");
    }
}

#[test]
fn every_reviewed_entry_is_found_in_the_census() {
    let Some(census) = census() else { return };
    for entry in content_policy::REVIEWED {
        let found = census
            .rows
            .iter()
            .any(|row| reviewed_key(&row.repository_url, &row.internal_name) == entry.key);
        assert!(found, "{entry:?} matches no census listing");
    }
}
