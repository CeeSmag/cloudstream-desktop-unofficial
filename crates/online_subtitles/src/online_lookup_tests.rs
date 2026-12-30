//! Which questions are asked, in which order, and what is made of the answers.

use super::*;
use crate::online_file::OnlineFile;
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
    let asked = site.asked();
    let of_files = asked.iter().filter(|asked| asked.starts_with("files"));
    assert_eq!(of_files.count(), 2, "to tell the twins apart: {asked:?}");
    let _ = ask(&lookup, &film_by_name("Sample", Some(2023)));
    assert_eq!(site.asked().len(), 4, "being unsure is remembered too");
}

/// "Sample" three times from 2021, with so many files at the site; `files_of` says what comes for the
/// episode of each.
fn twins(
    counts: [u32; 3],
    files_of: impl Fn(&str) -> Vec<OnlineFile> + Send + Sync + 'static,
) -> (OnlineSubtitles, Arc<TestSite>) {
    let twin = |(id, file_count): (&str, u32)| SiteTitle {
        file_count,
        ..title(id, "Sample", 2021, TitleKind::Series)
    };
    lookup_with(TestSite {
        titles: ["1", "2", "3"].into_iter().zip(counts).map(twin).collect(),
        ..TestSite::with_files(move |request| {
            Ok(answer(match request.made_by {
                MadeBy::People => files_of(request.title.text()),
                MadeBy::Machines => Vec::new(),
            }))
        })
    })
}

fn sample_episode() -> VideoQuery {
    query(Vec::new(), "Sample", Some(2021), episode(Some(1), 1))
}

fn is_choice(found: &Result<Found, FindError>) -> bool {
    matches!(found, Ok(Found::UnsureTitle(titles)) if titles.len() == 3)
}

#[test]
fn find_twins_nearly_empty_entries_do_not_hide_the_real_one() {
    let (lookup, site) = twins([3_012, 10, 1], |id| match id {
        "1" => vec![file("Sample.S01E01.720p.WEB", 5_600)],
        _ => Vec::new(),
    });
    assert_eq!(
        releases(ask(&lookup, &sample_episode())),
        ["Sample.S01E01.720p.WEB"]
    );
    assert_eq!(site.asked().len(), 3, "{:?}", site.asked());
    let _ = ask(&lookup, &sample_episode());
    assert_eq!(site.asked().len(), 3, "and it is remembered");
}

#[test]
fn find_twins_the_length_of_the_video_tells_them_apart() {
    let of_length = |fitting: &'static str| {
        move |id: &str| {
            let length_s = if id == fitting { 5_600 } else { 2_600 };
            vec![file(&format!("Of {id}"), length_s)]
        }
    };
    let (lookup, _) = twins([400, 300, 2], of_length("2"));
    assert_eq!(releases(ask(&lookup, &sample_episode())), ["Of 2"]);
    let (lookup, _) = twins([1, 3_012, 10], of_length("3"));
    let found = ask(&lookup, &sample_episode());
    assert_eq!(
        releases(found),
        ["Of 3"],
        "the one with most files does not fit"
    );
}

#[test]
fn find_twins_without_clear_evidence_stay_a_choice() {
    let fits = |id: &str| vec![file(&format!("Of {id}"), 5_600)];
    let (lookup, _) = twins([3_012, 10, 1], fits);
    assert!(
        is_choice(&ask(&lookup, &sample_episode())),
        "two of them fit"
    );

    let (lookup, _) = twins([3_012, 10, 1], |_| Vec::new());
    assert!(
        is_choice(&ask(&lookup, &sample_episode())),
        "none has a file"
    );

    let only_first = move |id: &str| if id == "1" { fits(id) } else { Vec::new() };
    let (lookup, _) = twins([300, 200, 1], only_first);
    let found = ask(&lookup, &sample_episode());
    assert!(is_choice(&found), "the second one is as likely: {found:?}");
    let (lookup, _) = twins([0, 0, 0], only_first);
    assert!(is_choice(&ask(&lookup, &sample_episode())), "nothing known");

    let refuted = move |id: &str| match id {
        "1" => fits(id),
        _ => vec![file("Short", 1_200)],
    };
    let (lookup, site) = twins([300, 290, 280], refuted);
    let found = ask(&lookup, &sample_episode());
    assert!(is_choice(&found), "the third one was never looked at");
    assert_eq!(site.asked().len(), 3, "at most two more requests");
}

/// The site lists episodes of other shows by their own ids; only the page tells whose they are.
#[test]
fn find_twins_a_page_of_another_title_is_none_of_them() {
    let twin = |id: &str| SiteTitle {
        file_count: 40,
        ..title(id, "Sample", 2021, TitleKind::Series)
    };
    let (lookup, _) = lookup_with(TestSite {
        titles: vec![twin("1"), twin("2")],
        ..TestSite::with_files(|request| {
            let is_real = request.title == tmdb("2");
            let (id, name) = if is_real {
                ("2", "Sample")
            } else {
                ("9", "Running Example")
            };
            Ok(FileAnswer {
                title: Some(title(id, name, 2021, TitleKind::Series)),
                ..answer(if is_real {
                    vec![file("Of 2", 5_600)]
                } else {
                    Vec::new()
                })
            })
        })
    });
    assert_eq!(releases(ask(&lookup, &sample_episode())), ["Of 2"]);
}

#[test]
fn find_twins_two_entries_of_one_title_are_the_same() {
    let twin = |id: &str| SiteTitle {
        file_count: 40,
        ..title(id, "Sample", 2021, TitleKind::Series)
    };
    let (lookup, _) = lookup_with(TestSite {
        titles: vec![twin("1"), twin("2")],
        ..TestSite::with_files(|_| {
            Ok(FileAnswer {
                title: Some(title("1", "Sample", 2021, TitleKind::Series)),
                ..answer(vec![file("Of both", 5_600)])
            })
        })
    });
    let of_both = |length_s| {
        let video = PlayingVideo {
            length_s: Some(length_s),
            release: String::new(),
        };
        releases(lookup.find(&sample_episode(), language("ar"), &video, &|| true))
    };
    assert_eq!(of_both(5_700), ["Of both"]);
    assert_eq!(of_both(3_000), ["Of both"], "there is no other title");
}

#[test]
fn find_twins_that_both_lead_to_another_title_stay_a_choice() {
    let twin = |id: &str| title(id, "Sample", 2021, TitleKind::Series);
    let (lookup, _) = lookup_with(TestSite {
        titles: vec![twin("1"), twin("2")],
        ..TestSite::with_files(|_| {
            Ok(FileAnswer {
                title: Some(title("9", "Running Example", 2021, TitleKind::Series)),
                ..answer(vec![file("Running.Example.S01E01", 5_600)])
            })
        })
    });
    let found = ask(&lookup, &sample_episode());
    assert!(matches!(&found, Ok(Found::UnsureTitle(_))), "{found:?}");
}

/// Two films of one name and year: what the first video showed says nothing about the second.
#[test]
fn find_twins_a_video_of_another_length_is_judged_anew() {
    let (lookup, _) = twins([400, 300, 2], |id| {
        let length_s = if id == "1" { 5_600 } else { 2_600 };
        vec![file(&format!("Of {id}"), length_s)]
    });
    assert_eq!(releases(ask(&lookup, &sample_episode())), ["Of 1"]);
    let shorter = PlayingVideo {
        length_s: Some(2_700),
        release: String::new(),
    };
    let found = lookup.find(&sample_episode(), language("ar"), &shorter, &|| true);
    assert_eq!(releases(found), ["Of 2"]);
}

#[test]
fn find_twins_are_not_looked_at_while_the_length_is_unknown() {
    let (lookup, site) = twins([3_012, 10, 1], |id| vec![file(id, 5_600)]);
    let unknown = PlayingVideo::default();
    let found = lookup.find(&sample_episode(), language("ar"), &unknown, &|| true);
    assert!(is_choice(&found));
    assert_eq!(site.asked().len(), 1);
    assert!(is_choice(&ask(&lookup, &sample_episode())), "two fit");
    assert_eq!(
        site.asked().len(),
        3,
        "a length that is known later is used: {:?}",
        site.asked()
    );
}

#[test]
fn find_a_name_without_a_year_is_a_choice() {
    let (lookup, site) = lookup_with(TestSite {
        titles: vec![title("1", "Sample Film", 2010, TitleKind::Film)],
        is_strict: true,
        ..TestSite::default()
    });
    let found = ask(&lookup, &film_by_name("Sample Film 1080p BluRay", None));
    assert!(
        matches!(&found, Ok(Found::UnsureTitle(titles)) if titles.len() == 1),
        "{found:?}"
    );
    assert_eq!(site.asked(), ["titles Sample Film Film None"]);
}

/// "Sample Woman 1984" is a name, "Sample Film 2010" a name and a year; the site knows which.
#[test]
fn find_a_number_behind_the_name_is_the_year_when_no_title_is_called_so() {
    let (lookup, site) = lookup_with(TestSite {
        titles: vec![
            title("1", "Sample Film", 2010, TitleKind::Film),
            title("2", "Sample Woman 1984", 2020, TitleKind::Film),
        ],
        is_strict: true,
        ..TestSite::with_files(|_| Ok(answer(vec![file("A", 5_600)])))
    });
    assert_eq!(
        releases(ask(&lookup, &film_by_name("Sample Film 2010", None))),
        ["A"]
    );
    assert_eq!(
        site.asked(),
        [
            "titles Sample Film 2010 Film None",
            "titles Sample Film Film Some((2009, 2011))",
            "files 1 Film People ar"
        ]
    );
    let woman = ask(&lookup, &film_by_name("Sample Woman 1984", None));
    assert!(matches!(woman, Ok(Found::UnsureTitle(titles)) if titles.len() == 1));
}

#[test]
fn find_a_page_of_one_episode_is_no_film() {
    let (lookup, site) = lookup_with(TestSite {
        titles: vec![
            title("1", "Sample Show", 2010, TitleKind::Film),
            title("2", "Sample Show", 2010, TitleKind::Series),
        ],
        ..TestSite::with_files(|_| Ok(answer(vec![file("A", 5_600)])))
    });
    let query = film_by_name("Sample Show S02E05 720p", Some(2010));
    assert_eq!(releases(ask(&lookup, &query)), ["A"]);
    assert_eq!(
        site.asked().last().map(String::as_str),
        Some("files 2 Episode { season: Some(2), episode: 5 } People ar")
    );
}

#[test]
fn find_files_of_another_title_are_last_and_programs_are_asked_when_nothing_else_is_there() {
    let titled = |files: Vec<OnlineFile>| FileAnswer {
        title: Some(title("42", "Sample Point", 2008, TitleKind::Series)),
        ..answer(files)
    };
    let wrong = "Pretty.Other.2013.1080p.WEB-DL.H264-GRP";
    let (lookup, _) = lookup_with(TestSite::with_files(move |request| {
        Ok(titled(match (request.made_by, request.place) {
            (MadeBy::People, Place::Episode { episode: 1, .. }) => {
                vec![file(wrong, 5_600), file("Sample.Point.S01E01.HDTV", 5_600)]
            }
            (MadeBy::People, _) => vec![file(wrong, 5_600)],
            (MadeBy::Machines, _) => vec![file("Made by a program", 5_600)],
        }))
    }));
    let of = |number| query(vec![tmdb("42")], "", None, episode(Some(1), number));
    assert_eq!(
        releases(ask(&lookup, &of(1))),
        ["Sample.Point.S01E01.HDTV", wrong]
    );
    assert_eq!(releases(ask(&lookup, &of(2))), ["Made by a program", wrong]);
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
