//! Asks the real TheSubtitleDB. Needs the internet, so it only runs on request, one at a time:
//! `cargo test -p online_subtitles --test live_lookup -- --ignored --test-threads=1`
//!
//! The titles are public facts (ids and names); nothing of a file's text is printed.
#![allow(clippy::expect_used, clippy::indexing_slicing, clippy::panic)] // test code: failing fast is the point

use std::sync::Arc;
use std::time::Duration;

use online_subtitles::{
    automatic_picks, FindError, Found, LanguageCode, OnlineSubtitles, Place, PlayingVideo,
    SiteError, SubtitleSite, TitleId, Tsdb, UreqSiteFetcher, VideoQuery,
};

fn lookup() -> OnlineSubtitles {
    OnlineSubtitles::new(Arc::new(Tsdb::new(Arc::new(UreqSiteFetcher::default()))))
}

fn arabic() -> LanguageCode {
    LanguageCode::new("ar").expect("a language")
}

fn of_minutes(minutes: u32) -> PlayingVideo {
    PlayingVideo {
        length_s: Some(minutes * 60),
        release: String::new(),
    }
}

#[test]
#[ignore = "needs the internet"]
fn a_known_film_has_arabic_files_that_can_be_downloaded() {
    let lookup = lookup();
    let query = VideoQuery {
        ids: vec![TitleId::imdb("tt1375666").expect("an id")],
        name: String::new(),
        year: None,
        place: Place::Film,
    };
    let found = lookup.find(&query, arabic(), &of_minutes(148), &|| true);
    let Ok(Found::Files(files)) = found else {
        panic!("files: {found:?}");
    };
    let picks = automatic_picks(&files);
    assert_eq!(picks.len(), 3);
    assert!(picks.iter().all(|one| !one.marks.other_version));
    std::thread::sleep(Duration::from_secs(1));
    let body = lookup.download(&picks[0].file.address).expect("a file");
    assert!(body.len() > 10_000);
}

#[test]
#[ignore = "needs the internet"]
fn an_unknown_title_is_an_answer_and_a_wrong_address_is_refused() {
    let site = Tsdb::new(Arc::new(UreqSiteFetcher::default()));
    let refused = site.download("https://api.thesubtitledb.org/v1/by-search?q=x");
    assert!(matches!(refused, Err(SiteError::Forbidden { .. })));
    let query = VideoQuery {
        ids: vec![TitleId::imdb("tt99999999").expect("an id")],
        name: String::new(),
        year: None,
        place: Place::Film,
    };
    let found = lookup().find(&query, arabic(), &of_minutes(90), &|| true);
    assert_eq!(found, Ok(Found::UnsureTitle(Vec::new())));
}

/// Names from a file (`CS_ONLINE_TITLES`, one title a line: name | year | film or series), to see how
/// many are found without an id.
#[test]
#[ignore = "needs the internet and a list of titles"]
#[allow(clippy::print_stdout)] // the answers are for the person who runs it
fn titles_by_name() -> Result<(), std::io::Error> {
    let Ok(list) = std::env::var("CS_ONLINE_TITLES") else {
        return Ok(());
    };
    let lookup = lookup();
    let (mut sure, mut unsure) = (0, 0);
    for line in std::fs::read_to_string(list)?.lines() {
        let cells: Vec<&str> = line.split('|').map(str::trim).collect();
        let [name, year, kind] = cells[..] else {
            continue;
        };
        let place = if kind == "film" {
            Place::Film
        } else {
            Place::Episode {
                season: Some(1),
                episode: 1,
            }
        };
        let query = VideoQuery {
            ids: Vec::new(),
            name: name.into(),
            year: year.parse().ok(),
            place,
        };
        let found = lookup.find(&query, arabic(), &PlayingVideo::default(), &|| {
            std::thread::sleep(Duration::from_millis(1_100));
            true
        });
        match found {
            Ok(Found::Files(files)) => {
                sure += 1;
                let first = files.first().map(|one| one.file.release.as_str());
                println!(
                    "sure    {name} ({year}): {} files, first {first:?}",
                    files.len()
                );
            }
            Ok(Found::UnsureTitle(titles)) => {
                unsure += 1;
                let names: Vec<_> = titles.iter().map(|t| (t.name.as_str(), t.year)).collect();
                println!("unsure  {name} ({year}): {names:?}");
            }
            Err(FindError::Site(SiteError::Wait { wait })) => panic!("asked to wait {wait:?}"),
            Err(error) => println!("error   {name} ({year}): {error}"),
        }
    }
    println!("{sure} sure, {unsure} unsure");
    Ok(())
}
