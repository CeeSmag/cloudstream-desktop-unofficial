use online_subtitles::{FileMarks, OnlineFile};
use player_api::find_language;

use super::*;

fn found(region: Option<&'static str>, marks: FileMarks) -> RankedFile {
    RankedFile {
        file: OnlineFile {
            address: "https://site.test/1".to_owned(),
            release: "Sample.Film.2010.1080p.BluRay.x264-GROUP".to_owned(),
            length_s: Some(5_400),
            lines: 900,
            fps_milli: None,
            hearing_impaired: false,
            machine_made: false,
            is_converted: false,
            region,
        },
        marks,
    }
}

#[test]
fn track_label_starts_with_the_language_and_says_where_it_is_from() {
    let arabic = find_language("ara").expect("Arabic");
    let people = found(None, FileMarks::default());
    assert_eq!(track_label(&arabic, &people), "Arabic (online)");
    let machine = found(
        None,
        FileMarks {
            machine_made: true,
            ..FileMarks::default()
        },
    );
    assert_eq!(
        track_label(&arabic, &machine),
        "Arabic (online, machine-made)"
    );
    let portuguese = find_language("por").expect("Portuguese");
    let region = found(Some("Brazil"), FileMarks::default());
    assert_eq!(
        track_label(&portuguese, &region),
        "Portuguese (online, Brazil)"
    );
}

#[test]
fn track_label_belongs_to_its_language_in_the_budget_and_the_menus() {
    use playback_session::matches_subtitle_label;
    let arabic = find_language("ara").expect("Arabic");
    let label = track_label(&arabic, &found(None, FileMarks::default()));
    assert!(matches_subtitle_label(&label, &arabic));
    assert!(!matches_subtitle_label(&label, &player_api::ENGLISH));
}
