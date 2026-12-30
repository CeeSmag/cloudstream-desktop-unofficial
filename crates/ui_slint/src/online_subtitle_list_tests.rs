use online_subtitles::{FileMarks, OnlineFile, TitleId};
use player_api::{find_language, ENGLISH};

use super::*;

fn arabic() -> Language {
    find_language("ara").expect("Arabic")
}

fn file(address: &str, marks: FileMarks) -> RankedFile {
    RankedFile {
        file: OnlineFile {
            address: address.to_owned(),
            release: format!("Sample.Film.2010.1080p.WEB-DL.x264-{address}"),
            length_s: Some(5_400),
            lines: 900,
            fps_milli: None,
            hearing_impaired: marks.hearing_impaired,
            machine_made: marks.machine_made,
            is_converted: false,
            region: None,
        },
        marks,
    }
}

fn view(searches: &[(Language, Option<LanguageSearch>)], titles: &[SiteTitle]) -> ListView {
    view_at(searches, titles, Instant::now())
}

fn view_at(
    searches: &[(Language, Option<LanguageSearch>)],
    titles: &[SiteTitle],
    now: Instant,
) -> ListView {
    list_view(&ListFacts {
        searches: searches
            .iter()
            .map(|(language, search)| (*language, search.as_ref()))
            .collect(),
        titles,
        can_ask: true,
        state_of: &|address| match address {
            "a" => FileState::Showing,
            _ => FileState::Offered,
        },
        now,
    })
}

fn notes(view: &ListView) -> Vec<String> {
    let note = |row: &ListRow| match row {
        ListRow::Language { name, note } => Some(format!("{name}: {note}")),
        ListRow::File { .. } => None,
    };
    view.rows.iter().filter_map(note).collect()
}

#[test]
fn list_view_without_a_language_points_to_the_languages() {
    assert_eq!(view(&[], &[]).message, Message::NoLanguage);
}

#[test]
fn list_view_an_episode_without_a_number_cannot_be_looked_up() {
    let facts = ListFacts {
        searches: vec![(ENGLISH, None)],
        titles: &[],
        can_ask: false,
        state_of: &|_| FileState::Offered,
        now: Instant::now(),
    };
    let view = list_view(&facts);
    assert_eq!(view.message, Message::NothingToAsk);
    assert!(view.rows.is_empty() && !view.is_searching);
}

#[test]
fn list_view_shows_each_language_as_soon_as_its_answer_is_there() {
    let files = LanguageSearch::Files(vec![
        file("a", FileMarks::default()),
        file(
            "b",
            FileMarks {
                hearing_impaired: true,
                other_version: true,
                ..FileMarks::default()
            },
        ),
        file(
            "c",
            FileMarks {
                other_title: true,
                ..FileMarks::default()
            },
        ),
    ]);
    let searches = [
        (arabic(), Some(files)),
        (ENGLISH, Some(LanguageSearch::Searching)),
    ];
    let view = view(&searches, &[]);
    assert_eq!(notes(&view), ["Arabic: 3 found", "English: Searching…"]);
    assert!(view.is_searching);
    let texts: Vec<(&str, bool, FileState)> = view
        .rows
        .iter()
        .filter_map(|row| match row {
            ListRow::File {
                marks,
                is_doubtful,
                state,
                ..
            } => Some((marks.as_str(), *is_doubtful, *state)),
            ListRow::Language { .. } => None,
        })
        .collect();
    assert_eq!(
        texts,
        [
            ("Fits this video's length", false, FileState::Showing),
            (
                "Made for another version · Hearing impaired",
                true,
                FileState::Offered
            ),
            (
                "Seems to be for another title or episode",
                true,
                FileState::Offered
            ),
        ]
    );
}

#[test]
fn list_view_nothing_found_is_said_per_language() {
    let searches = [
        (arabic(), Some(LanguageSearch::Files(Vec::new()))),
        (ENGLISH, None),
    ];
    let view = view(&searches, &[]);
    assert_eq!(
        notes(&view),
        ["Arabic: Nothing found", "English: Searching…"]
    );
    assert_eq!(view.message, Message::None);
}

#[test]
fn list_view_an_unsure_title_is_a_question() {
    let searches = [
        (arabic(), Some(LanguageSearch::UnsureTitle)),
        (ENGLISH, None),
    ];
    assert_eq!(view(&searches, &[]).message, Message::UnknownTitle);
    let title = |year, kind| SiteTitle {
        id: TitleId::tmdb("7").expect("id"),
        name: "Sample Kitchen".to_owned(),
        other_names: Vec::new(),
        year,
        kind,
        file_count: 0,
    };
    let titles = [
        title(Some(2023), TitleKind::Film),
        title(None, TitleKind::Series),
    ];
    assert_eq!(
        view(&searches, &titles).message,
        Message::WhichTitle(vec![
            "Sample Kitchen (2023, film)".to_owned(),
            "Sample Kitchen (series)".to_owned()
        ])
    );

    // Two that read the same are told apart by their names in their own languages.
    let abroad = SiteTitle {
        other_names: vec!["Sample Kitchen".to_owned(), "Cocina".to_owned()],
        ..title(Some(2023), TitleKind::Film)
    };
    let twins = [title(Some(2023), TitleKind::Film), abroad];
    assert_eq!(
        view(&searches, &twins).message,
        Message::WhichTitle(vec![
            "Sample Kitchen (2023, film)".to_owned(),
            "Sample Kitchen / Cocina (2023, film)".to_owned()
        ])
    );
}

#[test]
fn list_view_a_limit_says_when_to_try_again() {
    let since = Instant::now();
    let wait = Duration::from_secs(12 * 60 - 5);
    let searches = [(
        arabic(),
        Some(LanguageSearch::Failed(SiteError::Wait { wait }, since)),
    )];
    let text = |seconds| {
        let now = since + Duration::from_secs(seconds);
        view_at(&searches, &[], now).message
    };
    assert_eq!(
        text(0),
        Message::Failed(
            "Online subtitles are taking a break. Try again in 12 minutes.".to_owned(),
            false
        )
    );
    assert_eq!(
        text(700),
        Message::Failed(
            "Online subtitles are taking a break. Try again in a minute.".to_owned(),
            false
        )
    );
    assert!(matches!(text(800), Message::Failed(_, true)));
}

#[test]
fn list_view_a_failure_can_be_tried_again_at_once() {
    let error = SiteError::Network {
        reason: "no route".to_owned(),
    };
    let searches = [(
        arabic(),
        Some(LanguageSearch::Failed(error, Instant::now())),
    )];
    let view = view(&searches, &[]);
    assert_eq!(notes(&view), ["Arabic: Not searched"]);
    assert_eq!(
        view.message,
        Message::Failed("thesubtitledb.org can't be reached.".to_owned(), true)
    );
}
