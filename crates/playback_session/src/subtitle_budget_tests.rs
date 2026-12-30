//! Unit tests for `subtitle_budget`: even shares per preferred language, other languages dropped,
//! leftovers only after discovery, failure refunding, healthy-host reserve promotion, and
//! per-preferred-language satisfaction thresholds.

use std::collections::{HashMap, HashSet};

use core_model::SubtitleTrack;
use player_api::{find_language, Language, ENGLISH};

use super::*;

fn sub(lang: &str, url: &str) -> SubtitleTrack {
    SubtitleTrack {
        lang: lang.to_owned(),
        url: url.to_owned(),
        headers: None,
    }
}

fn many(lang: &str, host: &str, count: usize) -> Vec<SubtitleTrack> {
    (0..count)
        .map(|i| sub(lang, &format!("https://{host}/{lang}/{i}.vtt")))
        .collect()
}

fn language(code: &str) -> Language {
    find_language(code).expect("known language")
}

fn count_by_lang(tracks: &[SubtitleTrack]) -> HashMap<String, usize> {
    let mut counts = HashMap::new();
    for track in tracks {
        *counts.entry(track.lang.clone()).or_insert(0) += 1;
    }
    counts
}

#[test]
fn matches_subtitle_label_handles_iso_codes_and_qualified_names() {
    let arabic = language("ara");
    assert!(matches_subtitle_label("en", &ENGLISH));
    assert!(matches_subtitle_label("eng", &ENGLISH));
    assert!(matches_subtitle_label("en-US", &ENGLISH));
    assert!(matches_subtitle_label("English (SDH)", &ENGLISH));
    assert!(matches_subtitle_label("English - Forced", &ENGLISH));
    assert!(matches_subtitle_label("Arabic [CC]", &arabic));
    assert!(!matches_subtitle_label("French", &ENGLISH));
    assert!(!matches_subtitle_label("", &ENGLISH));
}

#[test]
fn language_shares_split_forty_evenly_with_the_remainder_first() {
    assert!(language_shares(0, MAX_SUBTITLE_DOWNLOADS).is_empty());
    assert_eq!(language_shares(1, MAX_SUBTITLE_DOWNLOADS), [40]);
    assert_eq!(language_shares(2, MAX_SUBTITLE_DOWNLOADS), [20, 20]);
    assert_eq!(language_shares(3, MAX_SUBTITLE_DOWNLOADS), [14, 13, 13]);
    assert_eq!(language_shares(4, MAX_SUBTITLE_DOWNLOADS), [10, 10, 10, 10]);
}

#[test]
fn filter_accepted_other_languages_are_never_downloaded_or_reserved() {
    let mut budget = QueueBudget::new(vec![language("ara"), ENGLISH], HashSet::new());
    let tracks = vec![
        sub("French", "https://s/fr1"),
        sub("French", "https://s/fr2"),
        sub("English (SDH)", "https://s/en1"),
        sub("ar", "https://s/ar1"),
        sub("ar", "https://s/ar1"),
    ];
    let accepted = budget.filter_accepted(&tracks);
    let urls: Vec<&str> = accepted.iter().map(|t| t.url.as_str()).collect();
    assert_eq!(urls, ["https://s/ar1", "https://s/en1"]);
    assert!(budget.reserve.is_empty());
    assert!(budget.open_leftovers().is_empty());
}

#[test]
fn filter_accepted_one_language_gets_all_forty() {
    let mut budget = QueueBudget::new(vec![ENGLISH], HashSet::new());
    let accepted = budget.filter_accepted(&many("English", "h.test", 476));
    assert_eq!(accepted.len(), MAX_SUBTITLE_DOWNLOADS);
    assert_eq!(budget.reserve.len(), MAX_RESERVE_PER_LANGUAGE);
}

#[test]
fn filter_accepted_holds_each_language_to_its_share_while_discovery_is_open() {
    let mut budget = QueueBudget::new(vec![ENGLISH, language("ara")], HashSet::new());
    // English is listed entirely first; Arabic only later.
    let english = budget.filter_accepted(&many("English", "en.test", 200));
    assert_eq!(
        english.len(),
        20,
        "English must not borrow Arabic's share early"
    );
    let arabic = budget.filter_accepted(&many("Arabic", "ar.test", 30));
    assert_eq!(
        arabic.len(),
        20,
        "Arabic listed last still gets its whole share"
    );
    assert_eq!(budget.active_total(), MAX_SUBTITLE_DOWNLOADS);
    assert!(budget.open_leftovers().is_empty());
}

#[test]
fn open_leftovers_gives_unfilled_slots_to_the_other_languages() {
    let mut budget = QueueBudget::new(vec![ENGLISH, language("ara")], HashSet::new());
    assert_eq!(
        budget
            .filter_accepted(&many("English", "en.test", 200))
            .len(),
        20
    );
    assert_eq!(
        budget.filter_accepted(&many("Arabic", "ar.test", 3)).len(),
        3
    );
    let leftovers = budget.open_leftovers();
    assert_eq!(leftovers.len(), 17);
    assert!(leftovers.iter().all(|track| track.lang == "English"));
    assert_eq!(budget.active_total(), MAX_SUBTITLE_DOWNLOADS);
    assert!(
        budget.open_leftovers().is_empty(),
        "a second call adds nothing"
    );
}

#[test]
fn open_leftovers_are_shared_fairly_between_languages_with_spares() {
    let chosen = vec![ENGLISH, language("ara"), language("fre")];
    let mut budget = QueueBudget::new(chosen, HashSet::new());
    let mut tracks = many("English", "en.test", 200);
    tracks.extend(many("Arabic", "ar.test", 1));
    tracks.extend(many("French", "fr.test", 100));
    let mut all = budget.filter_accepted(&tracks);
    all.extend(budget.open_leftovers());
    let counts = count_by_lang(&all);
    assert_eq!(all.len(), MAX_SUBTITLE_DOWNLOADS);
    assert_eq!(counts.get("Arabic"), Some(&1));
    // Arabic left 12 slots; English (14) and French (13) share them: 20 / 19 or 19 / 20.
    let english = counts.get("English").copied().unwrap_or(0);
    let french = counts.get("French").copied().unwrap_or(0);
    assert_eq!(english + french, 39);
    assert!(english.abs_diff(french) <= 1, "{english} vs {french}");
}

#[test]
fn reserve_is_per_language_so_a_late_language_keeps_its_spares() {
    let chosen = vec![ENGLISH, language("ara"), language("fre")];
    let mut budget = QueueBudget::new(chosen, HashSet::new());
    budget.filter_accepted(&many("English", "en.test", 300));
    budget.filter_accepted(&many("Arabic", "ar.test", 1));
    budget.filter_accepted(&many("French", "fr.test", 100));
    let leftovers = budget.open_leftovers();
    let counts = count_by_lang(&leftovers);
    assert!(
        counts.get("French").copied().unwrap_or(0) >= 5,
        "{counts:?}"
    );
}

#[test]
fn total_never_exceeds_forty_in_any_arrival_order() {
    let chosen = vec![ENGLISH, language("ara"), language("fre"), language("spa")];
    let mut seed: u64 = 0x9E37_79B9_7F4A_7C15;
    for round in 0..200 {
        let mut tracks = many("English", "en.test", 30);
        tracks.extend(many("Arabic", "ar.test", round % 12));
        tracks.extend(many("French", "fr.test", 25));
        tracks.extend(many("Spanish", "es.test", 4));
        tracks.extend(many("German", "de.test", 10));
        shuffle(&mut tracks, &mut seed);
        let mut budget = QueueBudget::new(chosen.clone(), HashSet::new());
        let mut accepted = Vec::new();
        for batch in tracks.chunks(7) {
            accepted.extend(budget.filter_accepted(batch));
            assert!(budget.active_total() <= MAX_SUBTITLE_DOWNLOADS);
        }
        let counts = count_by_lang(&accepted);
        assert!(counts.values().all(|&count| count <= 10), "{counts:?}");
        accepted.extend(budget.open_leftovers());
        assert_eq!(accepted.len(), MAX_SUBTITLE_DOWNLOADS);
        assert!(!accepted.iter().any(|track| track.lang == "German"));
        let unique: HashSet<&str> = accepted.iter().map(|t| t.url.as_str()).collect();
        assert_eq!(unique.len(), accepted.len());
    }
}

fn shuffle(tracks: &mut [SubtitleTrack], seed: &mut u64) {
    for i in (1..tracks.len()).rev() {
        *seed = seed
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        let j = usize::try_from(*seed >> 33).unwrap_or(0) % (i + 1);
        tracks.swap(i, j);
    }
}

#[test]
fn failed_track_refunds_slot_and_promotes_healthy_host_from_reserve() {
    let mut budget = QueueBudget::new(vec![ENGLISH], HashSet::new());
    let mut tracks = many("English", "dead.test", MAX_SUBTITLE_DOWNLOADS);
    // Reserve contains another dead-host track first, followed by a healthy-host track.
    tracks.push(sub("English", "https://dead.test/reserve-dead.vtt"));
    tracks.push(sub("English", "https://healthy.test/reserve-ok.vtt"));

    let initial = budget.filter_accepted(&tracks);
    assert_eq!(initial.len(), MAX_SUBTITLE_DOWNLOADS);

    let promoted = budget.on_failed(&initial[0]);
    assert_eq!(promoted.len(), 1);
    assert_eq!(
        promoted[0].url, "https://healthy.test/reserve-ok.vtt",
        "promotion must prefer a healthy host over the failed host"
    );
}

#[test]
fn failure_before_leftovers_promotes_only_the_same_language() {
    let mut budget = QueueBudget::new(vec![ENGLISH, language("ara")], HashSet::new());
    let english = budget.filter_accepted(&many("English", "en.test", 25));
    let arabic = budget.filter_accepted(&many("Arabic", "ar.test", 2));
    assert_eq!((english.len(), arabic.len()), (20, 2));
    // Arabic failing frees an Arabic slot; English spares must not take it yet.
    assert!(budget.on_failed(&arabic[0]).is_empty());
    let promoted = budget.on_failed(&english[0]);
    assert_eq!(promoted.len(), 1);
    assert_eq!(promoted[0].lang, "English");
}

#[test]
fn failure_after_leftovers_promotes_any_preferred_language() {
    let mut budget = QueueBudget::new(vec![ENGLISH, language("ara")], HashSet::new());
    budget.filter_accepted(&many("English", "en.test", 60));
    let arabic = budget.filter_accepted(&many("Arabic", "ar.test", 2));
    assert_eq!(budget.open_leftovers().len(), 18);
    let promoted = budget.on_failed(&arabic[0]);
    assert_eq!(promoted.len(), 1);
    assert_eq!(promoted[0].lang, "English");
    assert_eq!(budget.active_total(), MAX_SUBTITLE_DOWNLOADS);
}

#[test]
fn equal_reserve_tracks_promote_in_discovery_order() {
    let mut budget = QueueBudget::new(vec![ENGLISH], HashSet::new());
    let mut tracks = many("English", "a.test", MAX_SUBTITLE_DOWNLOADS);
    tracks.push(sub("English", "https://b.test/first.vtt"));
    tracks.push(sub("English", "https://b.test/second.vtt"));
    let initial = budget.filter_accepted(&tracks);
    let promoted = budget.on_failed(&initial[0]);
    assert_eq!(promoted[0].url, "https://b.test/first.vtt");
}

#[test]
fn failing_an_unknown_track_changes_nothing() {
    let mut budget = QueueBudget::new(vec![ENGLISH], HashSet::new());
    budget.filter_accepted(&many("English", "a.test", 3));
    assert!(budget
        .on_failed(&sub("English", "https://x.test/1.vtt"))
        .is_empty());
    assert_eq!(budget.active_total(), 3);
}

#[test]
fn preferred_satisfaction_requires_two_working_for_each_preferred_language() {
    let mut budget = QueueBudget::new(vec![language("ara"), ENGLISH], HashSet::new());

    assert!(!budget.is_preferred_satisfied());
    budget.on_ready("English");
    budget.on_ready("English (SDH)");
    budget.on_ready("English");
    assert!(!budget.is_preferred_satisfied());

    budget.on_ready("Arabic");
    assert!(!budget.is_preferred_satisfied());

    budget.on_ready("French");
    budget.on_ready("French");
    assert!(!budget.is_preferred_satisfied());

    budget.on_ready("ar");
    assert!(budget.is_preferred_satisfied());
}

#[test]
fn without_preferred_languages_nothing_is_wanted_or_accepted() {
    let mut budget = QueueBudget::new(Vec::new(), HashSet::new());
    assert!(budget.is_preferred_satisfied());
    assert!(budget
        .filter_accepted(&many("Spanish", "h.test", 5))
        .is_empty());
    assert!(!budget.accept_cached(&sub("Spanish", "https://h.test/c.vtt")));
    assert!(budget.open_leftovers().is_empty());
}

#[test]
fn cached_preferred_subtitles_count_toward_satisfaction_and_share() {
    let mut budget = QueueBudget::new(vec![ENGLISH, language("ara")], HashSet::new());
    assert!(budget.accept_cached(&sub("English", "https://c/1.vtt")));
    assert!(!budget.accept_cached(&sub("English", "https://c/1.vtt")));
    assert!(!budget.accept_cached(&sub("English", "   ")));
    assert!(!budget.accept_cached(&sub("French", "https://c/fr.vtt")));
    assert!(budget.accept_cached(&sub("en", "https://c/2.vtt")));
    assert_eq!(
        budget
            .filter_accepted(&many("English", "en.test", 30))
            .len(),
        18,
        "cached files use the language's share"
    );
}

#[test]
fn already_delivered_urls_are_skipped() {
    let delivered = HashSet::from(["https://en.test/English/0.vtt".to_owned()]);
    let mut budget = QueueBudget::new(vec![ENGLISH], delivered);
    assert_eq!(
        budget.filter_accepted(&many("English", "en.test", 3)).len(),
        2
    );
}

#[test]
fn a_language_without_files_keeps_room_while_the_others_share_the_leftovers() {
    let mut budget = QueueBudget::new(vec![language("ara"), ENGLISH], HashSet::new());
    budget.keep_room_for_missing();
    let provided = budget
        .filter_accepted(&many("English", "en.test", 80))
        .len()
        + budget.open_leftovers().len();
    assert_eq!(provided, MAX_SUBTITLE_DOWNLOADS - ROOM_FOR_MISSING_LANGUAGE);
    let found = budget.filter_accepted(&many("Arabic", "elsewhere.test", 5));
    assert_eq!(found.len(), ROOM_FOR_MISSING_LANGUAGE);
    assert_eq!(budget.active_total(), MAX_SUBTITLE_DOWNLOADS);
    assert_eq!(budget.files_of(&language("ara")), ROOM_FOR_MISSING_LANGUAGE);
}

#[test]
fn a_file_the_viewer_chose_is_taken_and_counted_in_a_full_budget() {
    let mut budget = QueueBudget::new(vec![ENGLISH], HashSet::new());
    budget.filter_accepted(&many("English", "en.test", 60));
    let chosen = sub("English (online)", "https://elsewhere.test/1");
    assert!(budget.accept_chosen(&chosen));
    assert!(!budget.accept_chosen(&chosen), "it is on its way");
    assert_eq!(budget.active_total(), MAX_SUBTITLE_DOWNLOADS + 1);

    budget.on_failed(&chosen);
    assert_eq!(
        budget.active_total(),
        MAX_SUBTITLE_DOWNLOADS,
        "no spare takes a slot that never was one"
    );
    assert!(budget.accept_chosen(&chosen), "it may be tried again");
    assert!(!budget.accept_chosen(&sub("French", "https://elsewhere.test/2")));
    assert!(!budget.accept_chosen(&sub("English", " ")));
}
