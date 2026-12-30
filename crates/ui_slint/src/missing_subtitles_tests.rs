use player_api::{find_language, ENGLISH};

use super::*;

const THERE: LanguageFacts = LanguageFacts {
    is_there: true,
    is_coming: false,
};
const COMING: LanguageFacts = LanguageFacts {
    is_there: false,
    is_coming: true,
};
const NOTHING: LanguageFacts = LanguageFacts {
    is_there: false,
    is_coming: false,
};
const AT_ONCE: Duration = Duration::ZERO;

#[test]
fn decide_only_languages_without_anything_are_missing() {
    let decision = decide(&[THERE, NOTHING, NOTHING], true, AT_ONCE);
    assert_eq!(decision.missing, [1, 2]);
    assert!(decision.is_final);
    let decision = decide(&[THERE, THERE], true, AT_ONCE);
    assert!(decision.missing.is_empty() && decision.is_final);
}

#[test]
fn decide_waits_for_the_providers_search() {
    let decision = decide(&[NOTHING], false, PATIENCE - Duration::from_millis(1));
    assert!(decision.missing.is_empty() && !decision.is_final);
}

#[test]
fn decide_a_search_that_brings_nothing_for_long_is_not_waited_for() {
    let decision = decide(&[COMING, NOTHING], false, PATIENCE);
    assert_eq!(decision.missing, [1]);
    assert!(!decision.is_final, "the file on its way may still fail");
}

#[test]
fn decide_a_file_on_its_way_is_waited_for_and_missed_once_it_fails() {
    let decision = decide(&[COMING], true, AT_ONCE);
    assert!(decision.missing.is_empty() && !decision.is_final);
    let decision = decide(&[NOTHING], true, AT_ONCE);
    assert_eq!(decision.missing, [0]);
}

fn inside(language: &str, title: &str) -> MediaTrack {
    MediaTrack {
        id: 1,
        kind: TrackKind::Subtitle,
        language: language.to_owned(),
        title: title.to_owned(),
        selected: false,
        external: false,
    }
}

#[test]
fn has_track_inside_only_a_full_track_of_the_language_counts() {
    let arabic = find_language("ara").expect("Arabic");
    assert!(has_track_inside(&[inside("ara", "")], &arabic));
    assert!(has_track_inside(&[inside("", "Arabic")], &arabic));
    assert!(has_track_inside(
        &[inside("ara", "Full (signs & dialogue)")],
        &arabic
    ));
    assert!(!has_track_inside(
        &[inside("ara", "Arabic [Forced]")],
        &arabic
    ));
    assert!(!has_track_inside(
        &[inside("eng", "Signs & Songs")],
        &ENGLISH
    ));
    assert!(!has_track_inside(&[inside("eng", "")], &arabic));

    let file = MediaTrack {
        external: true,
        ..inside("ara", "Arabic")
    };
    assert!(
        !has_track_inside(&[file], &arabic),
        "files are counted apart"
    );
    let sound = MediaTrack {
        kind: TrackKind::Audio,
        ..inside("ara", "Arabic")
    };
    assert!(!has_track_inside(&[sound], &arabic));
}
