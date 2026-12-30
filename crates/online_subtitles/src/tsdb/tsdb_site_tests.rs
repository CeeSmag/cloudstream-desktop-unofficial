//! The site through a fetcher that answers from a list, never the network.

use std::sync::Mutex;
use std::time::Duration;

use super::*;
use crate::site_pauses::Allowance;
use crate::subtitle_site::MadeBy;
use crate::title_id::TitleId;
use crate::video_query::{LanguageCode, Place};

/// Gives its replies in order and notes the addresses; without any left it cannot be reached.
#[derive(Default)]
struct ListFetcher {
    replies: Mutex<Vec<SiteReply>>,
    asked: Mutex<Vec<String>>,
}

impl SiteFetcher for ListFetcher {
    fn get(&self, address: &str, _max_bytes: u64) -> Result<SiteReply, SiteError> {
        self.asked.lock().expect("asked").push(address.to_owned());
        let mut replies = self.replies.lock().expect("replies");
        if replies.is_empty() {
            return Err(SiteError::Network {
                reason: "no network".into(),
            });
        }
        Ok(replies.remove(0))
    }
}

fn reply(status: u16, body: &str) -> SiteReply {
    SiteReply {
        status,
        allowance: Allowance::default(),
        body: body.as_bytes().to_vec(),
    }
}

fn site(replies: Vec<SiteReply>) -> (Tsdb, Arc<ListFetcher>) {
    let fetcher = Arc::new(ListFetcher {
        replies: Mutex::new(replies),
        ..ListFetcher::default()
    });
    (
        Tsdb::with_gap(Arc::clone(&fetcher) as Arc<dyn SiteFetcher>, Duration::ZERO),
        fetcher,
    )
}

fn film() -> FileRequest {
    FileRequest {
        title: TitleId::tmdb("42").expect("an id"),
        place: Place::Film,
        language: LanguageCode::new("ar").expect("a language"),
        made_by: MadeBy::People,
    }
}

fn asked(fetcher: &ListFetcher) -> usize {
    fetcher.asked.lock().expect("asked").len()
}

const FILE: &str = "https://api.thesubtitledb.org/get/G2UXEiZhRCTn9i3bHAOBYw";

#[test]
fn find_files_not_found_is_an_empty_answer_that_tells_what_is_unknown() {
    let (site, _) = site(vec![
        reply(
            404,
            r#"{"error":"not_found","message":"no episode S6E99 for this title"}"#,
        ),
        reply(
            404,
            r#"{"error":"not_found","message":"no title for imdb id 99999999"}"#,
        ),
    ]);
    assert!(site.find_files(&film()).expect("an answer").is_title_known);
    assert!(!site.find_files(&film()).expect("an answer").is_title_known);
}

#[test]
fn ask_after_too_many_requests_the_site_is_not_asked_again() {
    let too_many = SiteReply {
        allowance: Allowance {
            retry_after_s: Some(600),
            ..Allowance::default()
        },
        ..reply(429, "{}")
    };
    let (site, fetcher) = site(vec![too_many, reply(200, "{}")]);
    for _ in 0..3 {
        let refused = site.find_titles("Sample", TitleKind::Film, None);
        let Err(SiteError::Wait { wait }) = refused else {
            panic!("a waiting time: {refused:?}");
        };
        assert!(wait > Duration::from_secs(590) && wait <= Duration::from_secs(600));
    }
    assert_eq!(asked(&fetcher), 1);
    assert!(site.find_files(&film()).is_ok(), "files are counted apart");
    assert_eq!(site.download_wait(), None, "and so are downloads");
}

#[test]
fn ask_three_failures_in_a_row_stop_every_request() {
    let (site, fetcher) = site(Vec::new());
    for _ in 0..3 {
        assert!(matches!(
            site.find_files(&film()),
            Err(SiteError::Network { .. })
        ));
    }
    assert!(matches!(
        site.find_files(&film()),
        Err(SiteError::Wait { .. })
    ));
    assert!(matches!(site.download(FILE), Err(SiteError::Wait { .. })));
    assert!(site.download_wait().is_some_and(|wait| !wait.is_zero()));
    assert_eq!(asked(&fetcher), 3);
}

#[test]
fn download_only_a_file_of_the_site_is_asked_for() {
    let (site, fetcher) = site(vec![reply(200, "1\n00:00:01,000 --> 00:00:02,000\nhi\n")]);
    for bad in [
        "https://api.thesubtitledb.org/v1/by-search?q=x",
        "https://other.test/get/abcdefgh",
    ] {
        assert!(
            matches!(site.download(bad), Err(SiteError::Forbidden { .. })),
            "{bad}"
        );
    }
    assert_eq!(asked(&fetcher), 0);
    assert!(site
        .download(FILE)
        .is_ok_and(|body| body.starts_with(b"1\n")));
    assert!(site.owns(FILE) && !site.owns("https://other.test/get/abcdefgh"));
}

#[test]
fn download_a_link_that_ran_out_is_an_error_not_a_file() {
    let (site, _) = site(vec![
        reply(410, "expired"),
        reply(404, "{}"),
        reply(400, "{}"),
    ]);
    for status in [410, 404, 400] {
        assert_eq!(site.download(FILE), Err(SiteError::Status { status }));
    }
}

#[test]
fn ask_the_log_tells_numbers_but_no_address() {
    let (site, _) = site(vec![reply(200, "{}"), reply(200, "text")]);
    let ((), logged) = log_capture::captured(|| {
        let _ = site.find_titles("Hidden Name", TitleKind::Film, None);
        let _ = site.download(FILE);
    });
    assert!(logged.nothing_above(tracing::Level::DEBUG), "{logged:?}");
    for secret in ["Hidden", "G2UXEiZhRCTn9i3bHAOBYw", "https://"] {
        assert!(!logged.text.contains(secret), "{secret}: {logged:?}");
    }
}
