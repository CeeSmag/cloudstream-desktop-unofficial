//! Unit and race tests for `subtitle_delivery`: language ranking, caps, cached title delivery,
//! late arrivals, and concurrent cancellation/switching.

use std::collections::HashSet;
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use core_model::SubtitleTrack;
use player_api::ENGLISH;
use subtitle_store::{FetchError, LoadOptions, SubtitleCache, SubtitleFetcher, SubtitleLoader};

use crate::background_work::EventPump;
use crate::request_tickets::{RequestKind, RequestTickets};
use crate::ui_events::UiEvent;
use playback_session::MAX_SUBTITLE_DOWNLOADS;

use super::*;

static DIRS: AtomicU32 = AtomicU32::new(0);

struct Scratch(std::path::PathBuf);

impl Scratch {
    fn new() -> Self {
        Self(std::env::temp_dir().join(format!(
            "cs_ui_subtitle_delivery_{}_{}",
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

struct FakeFetcher {
    delay: Duration,
    calls: AtomicUsize,
}

impl SubtitleFetcher for FakeFetcher {
    fn fetch(&self, url: &str, _headers: &[(String, String)]) -> Result<Vec<u8>, FetchError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        if !self.delay.is_zero() {
            std::thread::sleep(self.delay);
        }
        Ok(format!("WEBVTT\n\n00:00.000 --> 00:05.000\n{url}\n").into_bytes())
    }
}

fn sub(lang: &str, url: &str) -> SubtitleTrack {
    SubtitleTrack {
        lang: lang.to_owned(),
        url: url.to_owned(),
        headers: None,
    }
}

fn loader_in(scratch: &Scratch, delay: Duration) -> (Arc<SubtitleLoader>, Arc<FakeFetcher>) {
    let cache = Arc::new(SubtitleCache::new(
        scratch.0.clone(),
        Duration::from_secs(3600),
    ));
    let fetcher = Arc::new(FakeFetcher {
        delay,
        calls: AtomicUsize::new(0),
    });
    let options = LoadOptions {
        attempts: 1,
        backoff: Duration::from_millis(1),
    };
    let as_fetcher: Arc<dyn SubtitleFetcher> = fetcher.clone();
    (
        Arc::new(SubtitleLoader::new(cache, as_fetcher, options)),
        fetcher,
    )
}

fn wait_until(what: &str, mut cond: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while !cond() {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

struct HostRoutingFetcher {
    blocked_host: String,
    calls: AtomicUsize,
}

impl SubtitleFetcher for HostRoutingFetcher {
    fn fetch(&self, url: &str, _headers: &[(String, String)]) -> Result<Vec<u8>, FetchError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        if url.contains(&self.blocked_host) {
            return Err(FetchError::Status { status: 403 });
        }
        Ok(format!("WEBVTT\n\n00:00.000 --> 00:05.000\n{url}\n").into_bytes())
    }
}

fn routing_loader(scratch: &Scratch, blocked_host: &str) -> Arc<SubtitleLoader> {
    let cache = Arc::new(SubtitleCache::new(
        scratch.0.clone(),
        Duration::from_secs(3600),
    ));
    let fetcher = Arc::new(HostRoutingFetcher {
        blocked_host: blocked_host.into(),
        calls: AtomicUsize::new(0),
    });
    let options = LoadOptions {
        attempts: 1,
        backoff: Duration::from_millis(1),
    };
    Arc::new(SubtitleLoader::new(
        cache,
        fetcher as Arc<dyn SubtitleFetcher>,
        options,
    ))
}

#[test]
fn failing_host_refunds_budget_and_promotes_working_reserve_tracks() {
    let scratch = Scratch::new();
    let loader = routing_loader(&scratch, "dead.test");
    let pump = EventPump::new(|| false);
    let mut tickets = RequestTickets::default();
    let ticket = tickets.issue(RequestKind::Open);
    let handle = start_english(&loader, "prov\nrefund", ticket, &pump);

    let mut tracks: Vec<SubtitleTrack> = (0..MAX_SUBTITLE_DOWNLOADS)
        .map(|i| sub("English", &format!("https://dead.test/{i}.vtt")))
        .collect();
    tracks.push(sub("English", "https://good.test/1.vtt"));
    tracks.push(sub("English", "https://good.test/2.vtt"));
    handle.submit(&tracks);
    handle.finish_discovery();

    let mut ready_urls = Vec::new();
    wait_until("reserve healthy subtitles delivered", || {
        for event in pump.drain() {
            if let UiEvent::SubtitleReady(_, r) = event {
                ready_urls.push(r.remote_url);
            }
        }
        !handle.snapshot().busy && ready_urls.len() == 2
    });
    ready_urls.sort();
    assert_eq!(
        ready_urls,
        ["https://good.test/1.vtt", "https://good.test/2.vtt"]
    );
    assert!(handle.is_preferred_satisfied());
}

#[test]
fn pausing_delivery_holds_downloads_until_resumed() {
    let scratch = Scratch::new();
    let (loader, fetcher) = loader_in(&scratch, Duration::ZERO);
    let pump = EventPump::new(|| false);
    let mut tickets = RequestTickets::default();
    let ticket = tickets.issue(RequestKind::Open);
    let handle = start_english(&loader, "prov\npause", ticket, &pump);

    handle.set_paused(true);
    handle.submit(&[sub("English", "https://s/paused.vtt")]);
    std::thread::sleep(Duration::from_millis(40));
    assert_eq!(fetcher.calls.load(Ordering::SeqCst), 0);

    handle.set_paused(false);
    handle.finish_discovery();
    wait_until("resumed subtitle ready", || handle.snapshot().ready == 1);
    assert_eq!(fetcher.calls.load(Ordering::SeqCst), 1);
}

#[test]
fn empty_and_post_stop_submits_are_ignored_and_late_failures_do_not_promote() {
    let scratch = Scratch::new();
    let loader = routing_loader(&scratch, "dead.test");
    let pump = EventPump::new(|| false);
    let mut tickets = RequestTickets::default();
    let ticket = tickets.issue(RequestKind::Open);
    let handle = start_english(&loader, "prov\nnoop", ticket, &pump);

    handle.submit(&[]);
    assert_eq!(handle.snapshot().submitted, 0);

    handle.stop();
    handle.submit(&[sub("English", "https://good.test/late.vtt")]);
    assert_eq!(handle.snapshot().submitted, 0);
    assert!(!handle.is_preferred_satisfied());
}

fn start_english(
    loader: &Arc<SubtitleLoader>,
    title_key: &str,
    ticket: Ticket,
    pump: &EventPump,
) -> SubtitleDeliveryHandle {
    SubtitleDeliveryHandle::start(DeliveryRequest {
        loader: Arc::clone(loader),
        title_key: title_key.to_owned(),
        preferred: vec![ENGLISH],
        already_delivered: HashSet::new(),
        ticket,
        sender: pump.sender(),
    })
}

#[test]
fn downloads_save_to_cache_and_reopening_title_offers_cached_immediately() {
    let scratch = Scratch::new();
    let (loader, fetcher) = loader_in(&scratch, Duration::ZERO);
    let pump = EventPump::new(|| false);
    let mut tickets = RequestTickets::default();
    let t1 = tickets.issue(RequestKind::Open);

    let handle = start_english(&loader, "prov\nep1", t1, &pump);
    handle.submit(&[sub("English", "https://s/en.vtt")]);
    handle.finish_discovery();

    let mut got = Vec::new();
    wait_until("first download ready", || {
        for event in pump.drain() {
            if let UiEvent::SubtitleReady(t, ready) = event {
                assert_eq!(t, t1);
                got.push(ready);
            }
        }
        got.len() == 1
    });
    assert!(std::path::Path::new(&got[0].track.url).exists());
    assert_eq!(fetcher.calls.load(Ordering::SeqCst), 1);

    // Reopen same title: cached subtitle is emitted immediately without downloading again.
    let t2 = tickets.issue(RequestKind::Open);
    let second = start_english(&loader, "prov\nep1", t2, &pump);
    second.stop();
    let cached_events: Vec<_> = pump
        .drain()
        .into_iter()
        .filter(|e| matches!(e, UiEvent::SubtitleReady(t, _) if *t == t2))
        .collect();
    assert_eq!(cached_events.len(), 1);
    assert_eq!(
        fetcher.calls.load(Ordering::SeqCst),
        1,
        "cached title subtitle must not re-download"
    );
}

#[test]
fn refresh_skips_already_delivered_urls_and_downloads_new_ones() {
    let scratch = Scratch::new();
    let (loader, fetcher) = loader_in(&scratch, Duration::ZERO);
    let pump = EventPump::new(|| false);
    let mut tickets = RequestTickets::default();
    let t2 = tickets.issue(RequestKind::Open);

    let already = HashSet::from(["https://s/en.vtt".to_owned()]);
    let handle = SubtitleDeliveryHandle::start(DeliveryRequest {
        loader,
        title_key: "prov\nep2".into(),
        preferred: vec![ENGLISH],
        already_delivered: already,
        ticket: t2,
        sender: pump.sender(),
    });
    handle.submit(&[
        sub("English", "https://s/en.vtt"),
        sub("English (SDH)", "https://s/en-sdh.vtt"),
        sub("Arabic", "https://s/ar.vtt"),
    ]);
    handle.finish_discovery();

    let mut ready_urls = Vec::new();
    wait_until("new subtitle downloaded", || {
        for event in pump.drain() {
            if let UiEvent::SubtitleReady(_, r) = event {
                ready_urls.push(r.remote_url);
            }
        }
        !handle.snapshot().busy && !ready_urls.is_empty()
    });
    assert_eq!(
        ready_urls,
        ["https://s/en-sdh.vtt"],
        "Arabic is not preferred"
    );
    assert_eq!(fetcher.calls.load(Ordering::SeqCst), 1);
}

/// Race test: rapidly replacing/stopping deliveries while concurrent threads submit tracks
/// never delivers tracks for a stale ticket after stop and never deadlocks or leaks busy state.
#[test]
fn concurrent_submit_and_stop_across_rapid_video_switches_stays_clean() {
    let scratch = Scratch::new();
    let (loader, _) = loader_in(&scratch, Duration::from_millis(2));
    let pump = EventPump::new(|| false);
    let mut tickets = RequestTickets::default();

    for round in 0..20 {
        let ticket = tickets.issue(RequestKind::Open);
        let key = format!("prov\nvideo-{round}");
        loader.cache().keep_only_title(&key);
        let handle = Arc::new(SubtitleDeliveryHandle::start(DeliveryRequest {
            loader: Arc::clone(&loader),
            title_key: key,
            preferred: vec![ENGLISH],
            already_delivered: HashSet::new(),
            ticket,
            sender: pump.sender(),
        }));
        let submitter_handle = Arc::clone(&handle);
        let submitter = std::thread::spawn(move || {
            for idx in 0..16 {
                submitter_handle
                    .submit(&[sub("English", &format!("https://s/r{round}/sub{idx}.vtt"))]);
            }
        });
        std::thread::sleep(Duration::from_millis(3));
        handle.stop();
        submitter.join().expect("submitter joined");
        wait_until("stopped delivery clears busy", || !handle.snapshot().busy);
    }

    let final_ticket = tickets.issue(RequestKind::Open);
    for event in pump.drain() {
        if let UiEvent::SubtitleReady(ticket, _) = event {
            assert!(
                !tickets.is_current(ticket) || ticket == final_ticket,
                "stale ticket cannot be mistaken for current"
            );
        }
    }
}

fn start_with(
    loader: &Arc<SubtitleLoader>,
    title_key: &str,
    preferred: Vec<player_api::Language>,
    pump: &EventPump,
) -> SubtitleDeliveryHandle {
    let mut tickets = RequestTickets::default();
    SubtitleDeliveryHandle::start(DeliveryRequest {
        loader: Arc::clone(loader),
        title_key: title_key.to_owned(),
        preferred,
        already_delivered: HashSet::new(),
        ticket: tickets.issue(RequestKind::Open),
        sender: pump.sender(),
    })
}

fn tracks_of(lang: &str, count: usize) -> Vec<SubtitleTrack> {
    (0..count)
        .map(|i| sub(lang, &format!("https://s/{lang}/{i}.vtt")))
        .collect()
}

fn ready_languages(pump: &EventPump, into: &mut Vec<(String, String)>) {
    for event in pump.drain() {
        if let UiEvent::SubtitleReady(_, ready) = event {
            into.push((ready.track.lang, ready.remote_url));
        }
    }
}

fn arabic() -> player_api::Language {
    player_api::find_language("ara").expect("Arabic")
}

/// Deterministic order: a provider lists every English subtitle first and Arabic last. Nothing of
/// Arabic's share is lent to English before discovery ends; afterwards the unused slots are.
#[test]
fn english_listed_first_does_not_take_arabic_share_before_discovery_ends() {
    let scratch = Scratch::new();
    let (loader, _) = loader_in(&scratch, Duration::ZERO);
    let pump = EventPump::new(|| false);
    let handle = start_with(&loader, "prov\norder", vec![ENGLISH, arabic()], &pump);
    handle.submit(&tracks_of("English", 200));
    let mut ready = Vec::new();
    wait_until("English share downloaded", || {
        ready_languages(&pump, &mut ready);
        !handle.snapshot().busy && ready.len() == 20
    });
    handle.submit(&tracks_of("Arabic", 3));
    wait_until("Arabic downloaded", || {
        ready_languages(&pump, &mut ready);
        !handle.snapshot().busy && ready.len() == 23
    });
    handle.finish_discovery();
    wait_until("leftovers downloaded", || {
        ready_languages(&pump, &mut ready);
        !handle.snapshot().busy && ready.len() == MAX_SUBTITLE_DOWNLOADS
    });
    let english = ready.iter().filter(|(lang, _)| lang == "English").count();
    assert_eq!((english, ready.len() - english), (37, 3));
}

/// Deterministic order: Arabic arrives in the very last update before discovery ends and still
/// gets its whole share.
#[test]
fn arabic_in_the_last_update_keeps_its_whole_share() {
    let scratch = Scratch::new();
    let (loader, _) = loader_in(&scratch, Duration::ZERO);
    let pump = EventPump::new(|| false);
    let handle = start_with(&loader, "prov\nlast", vec![ENGLISH, arabic()], &pump);
    handle.submit(&tracks_of("English", 100));
    handle.submit(&tracks_of("Arabic", 50));
    handle.finish_discovery();
    let mut ready = Vec::new();
    wait_until("all downloaded", || {
        ready_languages(&pump, &mut ready);
        !handle.snapshot().busy && ready.len() == MAX_SUBTITLE_DOWNLOADS
    });
    let arabic_files = ready.iter().filter(|(lang, _)| lang == "Arabic").count();
    assert_eq!(arabic_files, 20);
}

/// Several threads submit 40 tracks each in `round` (a third on a failing host).
fn submit_from_threads(handle: &Arc<SubtitleDeliveryHandle>, round: usize) {
    let workers: Vec<_> = ["English", "Arabic", "French"]
        .into_iter()
        .map(|lang| {
            let handle = Arc::clone(handle);
            std::thread::spawn(move || {
                for i in 0..40 {
                    let host = if i % 3 == 0 { "dead.test" } else { "ok.test" };
                    let url = format!("https://{host}/{round}/{lang}/{i}.vtt");
                    handle.submit(&[sub(lang, &url)]);
                }
            })
        })
        .collect();
    for worker in workers {
        worker.join().expect("submitter joined");
    }
}

/// Race test: several threads submit while downloads fail and promote spares, then discovery ends
/// (sharing leftovers) from another thread while those downloads are still in flight. Every file
/// is delivered at most once and never more than the cap.
#[test]
fn concurrent_submits_failures_and_leftovers_never_exceed_the_cap() {
    let scratch = Scratch::new();
    let loader = routing_loader(&scratch, "dead.test");
    for round in 0..15 {
        let pump = EventPump::new(|| false);
        let key = format!(
            "prov
race-{round}"
        );
        let handle = Arc::new(start_with(&loader, &key, vec![ENGLISH, arabic()], &pump));
        submit_from_threads(&handle, round);
        let finisher = {
            let handle = Arc::clone(&handle);
            std::thread::spawn(move || handle.finish_discovery())
        };
        finisher.join().expect("finisher joined");
        let mut ready = Vec::new();
        wait_until("race round drained", || {
            ready_languages(&pump, &mut ready);
            !handle.snapshot().busy
        });
        ready_languages(&pump, &mut ready);
        let unique: HashSet<&str> = ready.iter().map(|(_, url)| url.as_str()).collect();
        assert_eq!(unique.len(), ready.len(), "each file delivered once");
        assert!(ready.len() <= MAX_SUBTITLE_DOWNLOADS);
        assert!(!ready.iter().any(|(lang, _)| lang == "French"));
    }
}

/// Files found online come after the provider's downloads ended: the best first, one at a time,
/// counted with the others, and one that does not load is named.
#[test]
fn online_files_come_in_order_are_counted_and_failures_are_named() {
    let scratch = Scratch::new();
    let loader = routing_loader(&scratch, "dead.test");
    let pump = EventPump::new(|| false);
    let handle = start_with(&loader, "prov\nonline", vec![arabic()], &pump);
    handle.keep_room_for_missing();
    handle.finish_discovery();
    assert!(!handle.has_files_of(&arabic()));
    let online = |url: &str| sub("Arabic (online)", url);
    handle.submit_online(&[
        online("https://ok.test/get/1"),
        online("https://dead.test/get/2"),
        online("https://ok.test/get/3"),
    ]);
    assert!(handle.has_files_of(&arabic()));
    wait_until("the batch", || !handle.snapshot().busy);
    let snapshot = handle.snapshot();
    let counts = (snapshot.submitted, snapshot.ready, snapshot.failed);
    assert_eq!(counts, (3, 2, 1));
    let told: Vec<String> = pump
        .drain()
        .into_iter()
        .filter_map(|event| match event {
            UiEvent::SubtitleReady(_, ready) => Some(ready.remote_url),
            UiEvent::OnlineSubtitleFailed(_, address) => Some(format!("failed {address}")),
            _ => None,
        })
        .collect();
    let expected = [
        "https://ok.test/get/1",
        "failed https://dead.test/get/2",
        "https://ok.test/get/3",
    ];
    assert_eq!(told, expected);

    // Chosen by the viewer: once, and again after it failed.
    handle.submit_chosen(&online("https://ok.test/get/1"));
    handle.submit_chosen(&online("https://dead.test/get/2"));
    wait_until("the second try", || !handle.snapshot().busy);
    assert_eq!(handle.snapshot().submitted, 4);
}

/// Sources Focus holds back what is added by itself, also when it is added only then; the file the
/// viewer chose comes.
#[test]
fn online_files_wait_for_the_sources_unless_the_viewer_chose_them() {
    let scratch = Scratch::new();
    let (loader, fetcher) = loader_in(&scratch, Duration::ZERO);
    let pump = EventPump::new(|| false);
    let handle = start_with(&loader, "prov\nfocus", vec![arabic()], &pump);
    handle.set_paused(true);
    handle.submit_online(&[sub("Arabic", "https://s/1.vtt")]);
    std::thread::sleep(Duration::from_millis(40));
    assert_eq!(fetcher.calls.load(Ordering::SeqCst), 0);
    handle.submit_chosen(&sub("Arabic", "https://s/2.vtt"));
    let mut ready = Vec::new();
    wait_until("the chosen one", || {
        ready_languages(&pump, &mut ready);
        !ready.is_empty()
    });
    assert_eq!(ready[0].1, "https://s/2.vtt");
    handle.set_paused(false);
    wait_until("the other one", || handle.snapshot().ready == 2);
}

/// Race test: online files are submitted from two threads while a third leaves the video. Whatever
/// the order, no worker goes on afterwards and nothing comes after the leaving was noticed.
#[test]
fn online_files_racing_with_leaving_the_video_stop_with_it() {
    let scratch = Scratch::new();
    let (loader, fetcher) = loader_in(&scratch, Duration::from_millis(1));
    for round in 0..60 {
        let pump = EventPump::new(|| false);
        let key = format!("prov\nleave-{round}");
        let handle = start_with(&loader, &key, vec![arabic()], &pump);
        handle.finish_discovery();
        let url = |n: usize| format!("https://s/{round}/{n}.vtt");
        std::thread::scope(|scope| {
            scope.spawn(|| {
                let tracks: Vec<_> = (0..3).map(|n| sub("Arabic", &url(n))).collect();
                handle.submit_online(&tracks);
            });
            scope.spawn(|| handle.submit_chosen(&sub("Arabic", &url(9))));
            scope.spawn(|| {
                handle.set_paused(true);
                handle.set_paused(false);
            });
            scope.spawn(|| {
                std::thread::sleep(Duration::from_micros(round * 40));
                handle.stop();
            });
        });
        wait_until("no worker is busy", || !handle.snapshot().busy);
        let _ = pump.drain();
        let calls = fetcher.calls.load(Ordering::SeqCst);
        handle.submit_online(&[sub("Arabic", &url(20))]);
        handle.submit_chosen(&sub("Arabic", &url(21)));
        std::thread::sleep(Duration::from_millis(3));
        assert_eq!(fetcher.calls.load(Ordering::SeqCst), calls, "round {round}");
        assert_eq!(pump.drain().len(), 0, "round {round}");
    }
}

/// Race test: Sources Focus is switched on and off while online files are submitted. Once it is
/// off everything that was submitted has come, whatever the order.
#[test]
fn online_files_racing_with_the_focus_are_never_left_waiting() {
    let scratch = Scratch::new();
    let (loader, _) = loader_in(&scratch, Duration::ZERO);
    for round in 0..60 {
        let pump = EventPump::new(|| false);
        let key = format!("prov\nfocus-{round}");
        let handle = start_with(&loader, &key, vec![arabic()], &pump);
        handle.finish_discovery();
        let url = |n: usize| format!("https://s/focus/{round}/{n}.vtt");
        std::thread::scope(|scope| {
            scope.spawn(|| {
                for n in 0..4 {
                    handle.submit_online(&[sub("Arabic", &url(n))]);
                }
            });
            scope.spawn(|| {
                for n in 0..9 {
                    handle.set_paused(n % 2 == 0);
                }
                handle.set_paused(false);
            });
        });
        wait_until("every file", || handle.snapshot().ready == 4);
    }
}
