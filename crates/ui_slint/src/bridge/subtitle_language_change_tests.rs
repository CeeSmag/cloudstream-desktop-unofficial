//! Deterministic and race tests for restarting the open video's subtitle downloads when the
//! preferred languages change.

use std::collections::HashSet;
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use core_model::SubtitleTrack;
use player_api::{find_language, Language, ENGLISH};
use subtitle_store::{FetchError, LoadOptions, SubtitleCache, SubtitleFetcher, SubtitleLoader};

use crate::background_work::EventPump;
use crate::request_tickets::RequestKind;
use crate::ui_events::UiEvent;

use super::super::subtitle_delivery::DeliveryRequest;
use super::*;

static DIRS: AtomicU32 = AtomicU32::new(0);

struct Scratch(std::path::PathBuf);

impl Scratch {
    fn new() -> Self {
        Self(std::env::temp_dir().join(format!(
            "cs_ui_language_change_{}_{}",
            std::process::id(),
            DIRS.fetch_add(1, Ordering::SeqCst)
        )))
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A subtitle host that holds every download until the test opens the gate.
#[derive(Default)]
struct GatedHost {
    open: Mutex<bool>,
    opened: Condvar,
    started: AtomicUsize,
}

impl GatedHost {
    fn release(&self) {
        *self.open.lock().expect("gate") = true;
        self.opened.notify_all();
    }
}

impl SubtitleFetcher for GatedHost {
    fn fetch(&self, url: &str, _headers: &[(String, String)]) -> Result<Vec<u8>, FetchError> {
        self.started.fetch_add(1, Ordering::SeqCst);
        let mut open = self.open.lock().expect("gate");
        while !*open {
            open = self.opened.wait(open).expect("gate");
        }
        Ok(format!("WEBVTT\n\n00:00.000 --> 00:05.000\n{url}\n").into_bytes())
    }
}

fn loader_with(scratch: &Scratch, host: Arc<GatedHost>) -> Arc<SubtitleLoader> {
    let cache = Arc::new(SubtitleCache::new(
        scratch.0.clone(),
        Duration::from_secs(3600),
    ));
    let options = LoadOptions {
        attempts: 1,
        backoff: Duration::from_millis(1),
    };
    Arc::new(SubtitleLoader::new(cache, host, options))
}

fn open_host(scratch: &Scratch) -> Arc<SubtitleLoader> {
    let host = Arc::new(GatedHost::default());
    host.release();
    loader_with(scratch, host)
}

fn sub(lang: &str, url: &str) -> SubtitleTrack {
    SubtitleTrack {
        lang: lang.to_owned(),
        url: url.to_owned(),
        headers: None,
    }
}

fn arabic() -> Language {
    find_language("ara").expect("Arabic")
}

fn wait_until(what: &str, mut cond: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while !cond() {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// A delivery starter for `preferred` (empty = downloads off, like the product).
fn starter<'a>(
    loader: &'a Arc<SubtitleLoader>,
    pump: &'a EventPump,
    preferred: Vec<Language>,
) -> impl FnOnce(Ticket, HashSet<String>) -> Option<SubtitleDeliveryHandle> + 'a {
    move |ticket, already_delivered| {
        (!preferred.is_empty()).then(|| {
            SubtitleDeliveryHandle::start(DeliveryRequest {
                loader: Arc::clone(loader),
                title_key: "prov\ntitle".into(),
                preferred,
                already_delivered,
                ticket,
                sender: pump.sender(),
            })
        })
    }
}

fn open_session() -> Session {
    let mut session = Session::default();
    session.reset_for_new_open();
    session.open_ticket = Some(session.tickets.issue(RequestKind::Open));
    session
}

fn ready_urls(pump: &EventPump, ticket: Ticket, into: &mut Vec<String>) {
    for event in pump.drain() {
        if let UiEvent::SubtitleReady(got, ready) = event {
            assert_eq!(got, ticket, "files reach the open video's ticket");
            into.push(ready.remote_url);
        }
    }
}

#[test]
fn restart_delivery_without_an_open_video_starts_nothing() {
    let mut session = Session::default();
    let started = restart_delivery(&mut session, |_, _| panic!("nothing is open"));
    assert!(started.is_none());

    // A closed video's ticket is no longer current either.
    let mut closed = open_session();
    closed.abandon_open();
    assert!(restart_delivery(&mut closed, |_, _| panic!("closed")).is_none());
}

#[test]
fn restart_delivery_reuses_the_ticket_and_resubmits_known_subtitles() {
    let scratch = Scratch::new();
    let loader = open_host(&scratch);
    let pump = EventPump::new(|| false);
    let mut session = open_session();
    let ticket = session.open_ticket.expect("open");
    session.provider_subtitles = vec![
        sub("English", "https://s/en.vtt"),
        sub("Arabic", "https://s/ar.vtt"),
    ];
    session.sources_loading = false;

    let replaced = restart_delivery(&mut session, starter(&loader, &pump, vec![arabic()]));
    assert!(matches!(replaced, Some(None)), "nothing was running before");
    let mut urls = Vec::new();
    wait_until("Arabic delivered", || {
        ready_urls(&pump, ticket, &mut urls);
        urls.len() == 1
    });
    assert_eq!(urls, ["https://s/ar.vtt"]);
    assert!(session.tickets.is_current(ticket));
}

#[test]
fn restart_delivery_with_no_language_turns_downloads_off() {
    let scratch = Scratch::new();
    let loader = open_host(&scratch);
    let pump = EventPump::new(|| false);
    let mut session = open_session();
    restart_delivery(&mut session, starter(&loader, &pump, vec![ENGLISH]));
    assert!(session.subtitle_delivery.is_some());
    restart_delivery(&mut session, starter(&loader, &pump, Vec::new()));
    assert!(session.subtitle_delivery.is_none());
    assert!(
        session.is_preferred_subtitles_satisfied(),
        "stream checks never wait for subtitles that cannot come"
    );
}

/// Deterministic window: the viewer removes Arabic while an Arabic file is still downloading.
/// That late file is dropped, not delivered to the video.
#[test]
fn removed_language_file_in_flight_is_dropped_not_delivered() {
    let scratch = Scratch::new();
    let host = Arc::new(GatedHost::default());
    let loader = loader_with(&scratch, Arc::clone(&host));
    let pump = EventPump::new(|| false);
    let mut session = open_session();
    let ticket = session.open_ticket.expect("open");
    restart_delivery(&mut session, starter(&loader, &pump, vec![arabic()]));
    if let Some(delivery) = &session.subtitle_delivery {
        delivery.submit(&[sub("Arabic", "https://s/ar-late.vtt")]);
    }
    wait_until("Arabic download started", || {
        host.started.load(Ordering::SeqCst) == 1
    });

    let replaced = restart_delivery(&mut session, starter(&loader, &pump, Vec::new()));
    let old = replaced
        .flatten()
        .expect("the Arabic delivery was replaced");
    host.release();
    wait_until("old download finished", || !old.snapshot().busy);

    let mut urls = Vec::new();
    ready_urls(&pump, ticket, &mut urls);
    assert!(urls.is_empty(), "late file of a removed language: {urls:?}");
}

/// Deterministic window: the open has ended (every subtitle known) when the languages change, so
/// the new delivery shares leftovers at once: English listed first still leaves Arabic its files.
#[test]
fn restart_after_the_open_ended_shares_leftovers_over_every_known_subtitle() {
    let scratch = Scratch::new();
    let loader = open_host(&scratch);
    let pump = EventPump::new(|| false);
    let mut session = open_session();
    let ticket = session.open_ticket.expect("open");
    let mut known: Vec<SubtitleTrack> = (0..100)
        .map(|i| sub("English", &format!("https://s/en/{i}.vtt")))
        .collect();
    known.extend((0..3).map(|i| sub("Arabic", &format!("https://s/ar/{i}.vtt"))));
    session.provider_subtitles = known;
    session.sources_loading = false;

    restart_delivery(
        &mut session,
        starter(&loader, &pump, vec![ENGLISH, arabic()]),
    );
    let mut urls = Vec::new();
    wait_until("40 delivered", || {
        ready_urls(&pump, ticket, &mut urls);
        urls.len() == playback_session::MAX_SUBTITLE_DOWNLOADS
    });
    let arabic_files = urls.iter().filter(|url| url.contains("/ar/")).count();
    assert_eq!(arabic_files, 3);
}

/// Race test: the viewer changes languages again and again while downloads are in flight. Every
/// delivered file belongs to the open ticket, each replaced delivery stops, nothing hangs.
#[test]
fn rapid_language_changes_while_downloading_stay_clean() {
    let scratch = Scratch::new();
    let loader = open_host(&scratch);
    let pump = EventPump::new(|| false);
    let mut session = open_session();
    let ticket = session.open_ticket.expect("open");
    session.provider_subtitles = (0..30)
        .flat_map(|i| {
            [
                sub("English", &format!("https://s/en/{i}.vtt")),
                sub("Arabic", &format!("https://s/ar/{i}.vtt")),
            ]
        })
        .collect();
    let choices = [
        vec![ENGLISH],
        vec![arabic()],
        Vec::new(),
        vec![ENGLISH, arabic()],
    ];
    let mut replaced = Vec::new();
    for round in 0..200 {
        let preferred = choices[round % choices.len()].clone();
        let old = restart_delivery(&mut session, starter(&loader, &pump, preferred));
        replaced.extend(old.flatten());
    }
    if let Some(last) = session.subtitle_delivery.take() {
        last.stop();
        replaced.push(last);
    }
    for old in &replaced {
        wait_until("replaced delivery stopped", || !old.snapshot().busy);
    }
    let mut urls = Vec::new();
    ready_urls(&pump, ticket, &mut urls);
    assert!(urls.iter().all(|url| url.starts_with("https://s/")));
}
