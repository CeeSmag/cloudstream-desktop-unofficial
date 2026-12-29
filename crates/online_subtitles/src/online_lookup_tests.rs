//! Which questions are asked, in which order, and what is made of the answers.

use super::*;
use crate::test_site::{answer, file, language, title, tmdb, TestSite};

const FILM_S: u32 = 6_000;

fn video() -> PlayingVideo {
    PlayingVideo {
        length_s: Some(FILM_S),
        release: String::new(),
    }
}

fn query(ids: Vec<TitleId>, name: &str, year: Option<i32>, place: Place) -> VideoQuery {
    VideoQuery {
        ids,
        name: name.into(),
        year,
        place,
    }
}

fn film_by_name(name: &str, year: Option<i32>) -> VideoQuery {
    query(Vec::new(), name, year, Place::Film)
}

fn episode(season: Option<u32>, episode: u32) -> Place {
    Place::Episode { season, episode }
}

fn ask(lookup: &OnlineSubtitles, query: &VideoQuery) -> Result<Found, FindError> {
    lookup.find(query, language("ar"), &video(), &|| true)
}

fn releases(found: Result<Found, FindError>) -> Vec<String> {
    match found {
        Ok(Found::Files(files)) => files.into_iter().map(|one| one.file.release).collect(),
        other => panic!("files: {other:?}"),
    }
}

fn lookup_with(site: TestSite) -> (OnlineSubtitles, Arc<TestSite>) {
    let site = site.shared();
    let asked = Arc::clone(&site);
    (OnlineSubtitles::new(site), asked)
}

#[test]
fn find_by_id_asks_once_and_never_again() {
    let (lookup, site) = lookup_with(TestSite::with_files(|_| Ok(answer(vec![file("A", 5_600)]))));
    let query = query(vec![tmdb("42")], "Any Name", None, Place::Film);
    for _ in 0..3 {
        assert_eq!(releases(ask(&lookup, &query)), ["A"]);
    }
    assert_eq!(site.asked(), ["files 42 Film People ar"]);
    let _ = lookup.find(&query, language("en"), &video(), &|| true);
    assert_eq!(
        site.asked().len(),
        2,
        "another language is another question"
    );
}

#[test]
fn find_machine_made_files_only_when_people_made_none() {
    let (lookup, site) = lookup_with(TestSite::with_files(|request| {
        Ok(answer(match request.made_by {
            MadeBy::People => Vec::new(),
            MadeBy::Machines => vec![file("Machine", 5_600)],
        }))
    }));
    let query = query(vec![tmdb("42")], "", None, Place::Film);
    assert_eq!(releases(ask(&lookup, &query)), ["Machine"]);
    assert_eq!(
        site.asked(),
        ["files 42 Film People ar", "files 42 Film Machines ar"]
    );
}

#[test]
fn find_a_double_episode_under_its_first_number() {
    let (lookup, _) = lookup_with(TestSite::with_files(|request| {
        Ok(answer(match request.place {
            Place::Episode { episode: 11, .. } => vec![
                file("Sample.Show.S07E11E12.HDTV", 2_500),
                file("Sample.Show.S07E11.HDTV", 1_250),
                file("Sample Show", 1_250),
            ],
            _ => Vec::new(),
        }))
    }));
    let query = query(vec![tmdb("42")], "", None, episode(Some(7), 12));
    assert_eq!(
        releases(ask(&lookup, &query)),
        ["Sample.Show.S07E11E12.HDTV"]
    );
}

#[test]
fn find_an_anime_goes_on_to_the_other_id_when_its_own_has_nothing() {
    let (lookup, site) = lookup_with(TestSite::with_files(|request| {
        Ok(answer(if request.title == tmdb("42") {
            vec![file("By the other id", 1_300)]
        } else {
            Vec::new()
        }))
    }));
    let ids = vec![TitleId::mal("21").expect("an id"), tmdb("42")];
    let query = query(ids, "", None, episode(None, 5));
    assert_eq!(releases(ask(&lookup, &query)), ["By the other id"]);
    assert!(site
        .asked()
        .iter()
        .all(|question| !question.starts_with("titles")));
}

#[test]
fn find_an_id_of_another_kind_of_title_is_not_believed() {
    let (lookup, site) = lookup_with(TestSite {
        titles: vec![title("7", "Sample Show", 2010, TitleKind::Series)],
        ..TestSite::with_files(|request| {
            let is_film = request.title == tmdb("42");
            Ok(FileAnswer {
                title: Some(title(
                    "0",
                    "Other",
                    2010,
                    if is_film {
                        TitleKind::Film
                    } else {
                        TitleKind::Series
                    },
                )),
                ..answer(vec![file(if is_film { "Wrong" } else { "Right" }, 5_600)])
            })
        })
    });
    let query = query(
        vec![tmdb("42")],
        "Sample Show",
        Some(2010),
        episode(Some(1), 2),
    );
    assert_eq!(releases(ask(&lookup, &query)), ["Right"]);
    assert_eq!(site.asked().len(), 3);
}

#[test]
fn find_by_name_a_sure_title_is_taken_and_remembered() {
    let (lookup, site) = lookup_with(TestSite {
        titles: vec![
            title("1", "Sample", 2023, TitleKind::Film),
            title("2", "Sample House", 2023, TitleKind::Film),
        ],
        ..TestSite::with_files(|_| Ok(answer(vec![file("A", 5_600)])))
    });
    let query = film_by_name("فيلم Sample (2023) مترجم", None);
    assert_eq!(releases(ask(&lookup, &query)), ["A"]);
    assert_eq!(releases(ask(&lookup, &query)), ["A"]);
    assert_eq!(
        site.asked(),
        [
            "titles Sample Film Some((2022, 2024))",
            "files 1 Film People ar"
        ]
    );
}

#[test]
fn find_by_name_in_the_providers_language_is_confirmed_by_the_titles_other_names() {
    let with_names = |id: &str| SiteTitle {
        other_names: if id == "1" {
            vec!["لعبة المثال".into()]
        } else {
            vec!["غيرها".into()]
        },
        ..title(id, "Sample Game", 2021, TitleKind::Series)
    };
    let (lookup, site) = lookup_with(TestSite {
        titles: vec![
            title("1", "Sample Game", 2021, TitleKind::Series),
            title("2", "Sample Game: Backstage", 2021, TitleKind::Series),
        ],
        ..TestSite::with_files(move |request| {
            Ok(FileAnswer {
                title: Some(with_names(request.title.text())),
                ..answer(vec![file(&format!("Of {}", request.title.text()), 3_000)])
            })
        })
    });
    let query = query(
        Vec::new(),
        "مسلسل لعبه المثّال",
        Some(2021),
        episode(Some(1), 1),
    );
    assert_eq!(releases(ask(&lookup, &query)), ["Of 1"]);
    assert_eq!(
        site.asked().len(),
        3,
        "the search and one page each: {:?}",
        site.asked()
    );
}

#[test]
fn find_an_unsure_title_is_a_choice_and_never_a_guess() {
    let twins: Vec<SiteTitle> = (1..9)
        .map(|n| title(&n.to_string(), "Sample", 2023, TitleKind::Film))
        .collect();
    let (lookup, site) = lookup_with(TestSite {
        titles: twins,
        ..TestSite::with_files(|_| Ok(answer(vec![file("A", 5_600)])))
    });
    let found = ask(&lookup, &film_by_name("Sample", Some(2023)));
    assert!(
        matches!(&found, Ok(Found::UnsureTitle(titles)) if titles.len() == 5),
        "{found:?}"
    );
    let without_year = ask(&lookup, &film_by_name("Sample", None));
    assert!(
        matches!(without_year, Ok(Found::UnsureTitle(_))),
        "{without_year:?}"
    );
    assert!(site
        .asked()
        .iter()
        .all(|question| question.starts_with("titles")));
    let _ = ask(&lookup, &film_by_name("Sample", Some(2023)));
    assert_eq!(site.asked().len(), 2, "being unsure is remembered too");
}

#[test]
fn find_a_wrong_year_still_offers_titles_to_choose_from() {
    let (lookup, site) = lookup_with(TestSite {
        titles: vec![title("1", "Sample", 1999, TitleKind::Film)],
        ..TestSite::default()
    });
    let found = ask(&lookup, &film_by_name("Sample", Some(2023)));
    assert!(
        matches!(&found, Ok(Found::UnsureTitle(titles)) if titles.len() == 1),
        "{found:?}"
    );
    assert_eq!(site.asked().len(), 2);
}

#[test]
fn find_without_a_name_or_id_asks_nothing() {
    let (lookup, site) = lookup_with(TestSite::default());
    assert_eq!(
        ask(&lookup, &film_by_name("  ", None)),
        Ok(Found::UnsureTitle(Vec::new()))
    );
    assert!(site.asked().is_empty());
}

#[test]
fn find_the_season_in_the_name_is_used() {
    let (lookup, site) = lookup_with(TestSite::with_files(|_| Ok(answer(vec![file("A", 1_300)]))));
    let query = query(
        vec![tmdb("42")],
        "Sample Show الموسم الثاني",
        None,
        episode(None, 3),
    );
    let _ = ask(&lookup, &query);
    assert_eq!(
        site.asked(),
        ["files 42 Episode { season: Some(2), episode: 3 } People ar"]
    );
}

#[test]
fn find_errors_are_not_remembered_and_stopping_asks_nothing_more() {
    let (lookup, site) = lookup_with(TestSite::with_files(|_| {
        Err(SiteError::Network {
            reason: "lost".into(),
        })
    }));
    let query = query(vec![tmdb("42")], "", None, Place::Film);
    assert!(ask(&lookup, &query).is_err() && ask(&lookup, &query).is_err());
    assert_eq!(site.asked().len(), 2);
    let stopped = lookup.find(&query, language("ar"), &video(), &|| false);
    assert_eq!(stopped, Err(FindError::Stopped));
    assert_eq!(site.asked().len(), 2);
}

#[test]
fn find_the_log_has_one_line_with_counts_and_no_names() {
    let (lookup, _) = lookup_with(TestSite::with_files(|_| Ok(answer(vec![file("A", 5_600)]))));
    let query = query(vec![tmdb("4242")], "Hidden Name", None, Place::Film);
    let (_, first) = log_capture::captured(|| ask(&lookup, &query));
    assert_eq!(first.count(tracing::Level::INFO), 1, "{first:?}");
    let normal: String = first
        .text
        .lines()
        .filter(|line| line.contains("INFO"))
        .collect();
    assert!(
        normal.contains("files=1") && !normal.contains("Hidden"),
        "{normal}"
    );
    assert!(!first.text.contains("https://"), "{first:?}");
    let (_, again) = log_capture::captured(|| ask(&lookup, &query));
    assert!(
        again.nothing_above(tracing::Level::DEBUG),
        "nothing was asked: {again:?}"
    );
}

#[test]
fn download_the_same_file_is_taken_from_the_site_once() {
    let address = "https://sub.test/get/a".to_owned();
    let (lookup, site) = lookup_with(TestSite {
        bodies: [(address.clone(), b"text".to_vec())].into(),
        ..TestSite::default()
    });
    assert!(lookup.owns(&address) && !lookup.owns("https://other.test/a"));
    for _ in 0..3 {
        assert_eq!(lookup.download(&address), Ok(b"text".to_vec()));
    }
    assert_eq!(site.asked().len(), 1);
    assert!(lookup.download("https://sub.test/get/gone").is_err());
    assert!(lookup.download("https://sub.test/get/gone").is_err());
    assert_eq!(site.asked().len(), 3, "a failure is not remembered");
}
