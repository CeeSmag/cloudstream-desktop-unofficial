use super::*;
use std::collections::HashSet;

/// A reviewed list of made-up plugins (the real names are not in the repository).
const SAMPLE: &[ReviewedPlugin] = &[ReviewedPlugin {
    // reviewed_key("https://github.com/example-owner/example-videos", "ExampleTube")
    key: 0xd52d_265b_5c2d_9bf0,
    reason: "Videos from a made-up site",
    non_content: false,
}];

const SAMPLE_REPO: &str = "https://github.com/example-owner/example-videos";

#[test]
fn the_sample_key_is_what_reviewed_key_computes() {
    assert_eq!(
        reviewed_key(SAMPLE_REPO, "ExampleTube"),
        SAMPLE.first().map_or(0, |entry| entry.key)
    );
}

#[test]
fn every_entry_has_a_reason() {
    for item in REVIEWED {
        assert!(!item.reason.trim().is_empty(), "{item:?} needs a reason");
    }
}

#[test]
fn no_plugin_is_listed_twice() {
    let mut seen = HashSet::new();
    for item in REVIEWED {
        assert!(seen.insert(item.key), "duplicate {item:?}");
    }
}

#[test]
fn entries_match_any_spelling_of_their_repository() {
    for url in [
        "https://raw.githubusercontent.com/example-owner/example-videos/refs/heads/builds/repo.json",
        "https://raw.githubusercontent.com/Example-Owner/Example-Videos/builds/repo.json",
        "https://cdn.jsdelivr.net/gh/example-owner/example-videos@builds/repo.json",
    ] {
        assert!(find_reviewed(SAMPLE, url, "ExampleTube").is_some(), "{url}");
    }
}

#[test]
fn a_same_named_plugin_in_another_repository_is_not_reviewed() {
    let elsewhere = "https://raw.githubusercontent.com/someone/games/builds/repo.json";
    assert!(find_reviewed(SAMPLE, elsewhere, "ExampleTube").is_none());
    // Internal names are matched exactly.
    assert!(find_reviewed(SAMPLE, SAMPLE_REPO, "exampletube").is_none());
}

#[test]
fn one_entry_is_the_non_content_one() {
    let non_content: Vec<_> = REVIEWED.iter().filter(|item| item.non_content).collect();
    assert_eq!(non_content.len(), 1);
    for item in REVIEWED {
        assert_eq!(
            item.non_content,
            item.reason == NON_CONTENT_REASON,
            "{item:?}"
        );
    }
}

#[test]
fn keys_differ_by_repository_and_by_name() {
    let base = reviewed_key(SAMPLE_REPO, "ExampleTube");
    assert_ne!(base, reviewed_key(SAMPLE_REPO, "ExampleTube2"));
    assert_ne!(
        base,
        reviewed_key(
            "https://github.com/other-owner/example-videos",
            "ExampleTube"
        )
    );
    // The separator keeps "a" + "bc" apart from "ab" + "c".
    assert_ne!(
        reviewed_key("https://github.com/o/a", "bc"),
        reviewed_key("https://github.com/o/ab", "c")
    );
}
