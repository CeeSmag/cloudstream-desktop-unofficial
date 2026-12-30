//! Asks the real TheSubtitleDB. Needs the internet, so it only runs on request, one at a time:
//! `cargo test -p online_subtitles --test live_lookup -- --ignored --test-threads=1`
//!
//! The titles are public facts (ids and names); nothing of a file's text is printed.
#![allow(clippy::expect_used, clippy::indexing_slicing, clippy::panic)] // test code: failing fast is the point

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use online_subtitles::{
    automatic_picks, FindError, Found, LanguageCode, OnlineSubtitles, Place, PlayingVideo,
    SiteError, SiteFetcher, SiteReply, SubtitleSite, TitleId, Tsdb, UreqSiteFetcher, VideoQuery,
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

/// Answers of the site in a folder, so that a second run over the same titles asks for nothing again.
struct KeptAnswers {
    site: UreqSiteFetcher,
    folder: Option<PathBuf>,
    /// Every address with its answer.
    asked: Mutex<Vec<(String, Vec<u8>)>>,
}

impl KeptAnswers {
    fn kept_or_asked(&self, address: &str, max_bytes: u64) -> Result<SiteReply, SiteError> {
        let name: String = address
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
            .collect();
        let file = self.folder.as_ref().map(|folder| folder.join(name));
        if let Some(body) = file.as_ref().and_then(|file| std::fs::read(file).ok()) {
            let is_refusal = body.windows(7).take(20).any(|part| part == b"\"error\"");
            return Ok(SiteReply {
                status: if is_refusal { 404 } else { 200 },
                body,
                ..SiteReply::default()
            });
        }
        let reply = self.site.get(address, max_bytes)?;
        if let (Some(file), 200 | 404) = (file, reply.status) {
            std::fs::write(file, &reply.body).expect("kept");
        }
        Ok(reply)
    }

    /// Whether an answer about the title `id` holds the file at `address`.
    fn is_file_of(&self, address: &str, id: &str) -> bool {
        let asked = self.asked.lock().expect("asked");
        let name = address.rsplit('/').next().unwrap_or_default();
        let name = name.split('?').next().unwrap_or_default().as_bytes();
        let holds = |body: &[u8]| body.windows(name.len().max(1)).any(|part| part == name);
        let is_of_title = |address: &str| address.contains(&format!("/{id}"));
        asked
            .iter()
            .any(|(address, body)| is_of_title(address) && holds(body))
    }
}

impl SiteFetcher for KeptAnswers {
    fn get(&self, address: &str, max_bytes: u64) -> Result<SiteReply, SiteError> {
        let reply = self.kept_or_asked(address, max_bytes)?;
        let asked = (address.to_owned(), reply.body.clone());
        self.asked.lock().expect("asked").push(asked);
        Ok(reply)
    }
}

/// One line of the list: name ; year ; "film" or "S1E2" ; minutes ; id of the right title.
fn read_line(line: &str) -> Option<(VideoQuery, PlayingVideo, String)> {
    let cells: Vec<&str> = line.split(" ; ").map(str::trim).collect();
    let [name, year, place, minutes, id] = cells[..] else {
        return None;
    };
    let numbers = place.trim_start_matches('S').split_once('E');
    let place = numbers.map_or(Some(Place::Film), |(season, episode)| {
        Some(Place::Episode {
            season: season.parse().ok(),
            episode: episode.parse().ok()?,
        })
    })?;
    let query = VideoQuery {
        ids: Vec::new(),
        name: name.into(),
        year: year.parse().ok(),
        place,
    };
    Some((query, of_minutes(minutes.parse().ok()?), id.to_owned()))
}

/// Names from a file (`CS_ONLINE_TITLES`, see [`read_line`]; the cells stand between " ; "), to see
/// how many are found without an id. `CS_ONLINE_ANSWERS` names a folder that keeps the answers.
/// "right title" says nothing about the episode: read the names of the files it would load.
#[test]
#[ignore = "needs the internet and a list of titles"]
#[allow(clippy::print_stdout)] // the answers are for the person who runs it
fn titles_by_name() -> Result<(), std::io::Error> {
    let Ok(list) = std::env::var("CS_ONLINE_TITLES") else {
        return Ok(());
    };
    let fetcher = Arc::new(KeptAnswers {
        site: UreqSiteFetcher::default(),
        folder: std::env::var_os("CS_ONLINE_ANSWERS").map(PathBuf::from),
        asked: Mutex::default(),
    });
    let lookup = OnlineSubtitles::new(Arc::new(Tsdb::new(Arc::clone(&fetcher) as _)));
    let mut counts = BTreeMap::new();
    for line in std::fs::read_to_string(list)?.lines() {
        let Some((query, video, id)) = read_line(line) else {
            continue;
        };
        let before = fetcher.asked.lock().expect("asked").len();
        let found = lookup.find(&query, arabic(), &video, &|| true);
        let asked = fetcher.asked.lock().expect("asked").len() - before;
        let (verdict, details) = match found {
            Err(FindError::Site(SiteError::Wait { wait })) => panic!("asked to wait {wait:?}"),
            Err(error) => ("error", error.to_string()),
            Ok(Found::Files(files)) => {
                let picks: Vec<&str> = automatic_picks(&files)
                    .iter()
                    .map(|one| one.file.release.as_str())
                    .collect();
                let first = files.first().map(|one| one.file.address.as_str());
                let verdict = match first {
                    Some(first) if !fetcher.is_file_of(first, &id) => "WRONG",
                    Some(_) if !picks.is_empty() => "right title",
                    _ => "a title without a file",
                };
                (verdict, format!("{picks:?} of {}", files.len()))
            }
            Ok(Found::UnsureTitle(titles)) => {
                let number = id.rsplit('/').next().unwrap_or_default();
                let is_offered = titles
                    .iter()
                    .any(|title| format!("{:?}", title.id).contains(&format!("{number:?}")));
                let names: Vec<_> = titles.iter().map(|t| (t.name.as_str(), t.year)).collect();
                let verdict = if is_offered { "choice" } else { "missing" };
                (verdict, format!("{names:?}"))
            }
        };
        *counts.entry(verdict).or_insert(0) += 1;
        println!("{verdict} ({asked}): {} -> {details}", query.name);
    }
    println!("{counts:?}");
    Ok(())
}
