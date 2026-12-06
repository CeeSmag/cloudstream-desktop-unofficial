//! Opening a title page on the UI thread, against a real (headless) window and real services.
//!
//! The replies are shaped like real `load` replies (an announced film with a logo, a trailer and
//! recommended titles, as one provider sent it), with made-up names and `.test` hosts.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use core_model::LoadDetails;
use poster_artwork::{ArtworkError, ArtworkFetcher, ArtworkLoader, ArtworkLoaderConfig};
use slint::{ComponentHandle, Model};

use super::show_details;
use crate::bridge::details_page::details_page;
use crate::bridge::session::DetailsTarget;
use crate::bridge::test_bridge::TestBridge;
use crate::bridge::trailer_playback::show_found_trailers;
use crate::request_tickets::RequestKind;
use crate::TitlePageExtras;

struct RecordingFetcher(Mutex<Vec<String>>);

impl RecordingFetcher {
    fn new() -> Arc<Self> {
        Arc::new(Self(Mutex::new(Vec::new())))
    }

    fn has_suffix(&self, suffix: &str) -> bool {
        self.0
            .lock()
            .expect("urls")
            .iter()
            .any(|url| url.ends_with(suffix))
    }

    fn count_suffix(&self, suffix: &str) -> usize {
        self.0
            .lock()
            .expect("urls")
            .iter()
            .filter(|url| url.ends_with(suffix))
            .count()
    }
}

impl ArtworkFetcher for RecordingFetcher {
    fn fetch(&self, url: &str, _headers: &[(String, String)]) -> Result<Vec<u8>, ArtworkError> {
        self.0.lock().expect("urls").push(url.to_owned());
        Err(ArtworkError::Status(404))
    }
}

fn wait_for(condition: impl Fn() -> bool) -> bool {
    let deadline = Instant::now() + Duration::from_secs(2);
    while Instant::now() < deadline {
        if condition() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    condition()
}

fn bridge_with_recorder(label: &str) -> (TestBridge, Arc<RecordingFetcher>) {
    let fetcher = RecordingFetcher::new();
    let loader = Arc::new(ArtworkLoader::new(
        Arc::clone(&fetcher) as Arc<dyn ArtworkFetcher>,
        ArtworkLoaderConfig {
            workers: 2,
            memory_budget_bytes: 0,
            disk: None,
            ephemeral_disk: None,
        },
    ));
    (TestBridge::with_artwork(label, loader), fetcher)
}

/// An announced film: "Coming soon", a logo, a trailer and two recommended titles.
const ANNOUNCED_FILM: &str = r#"{
  "name": "Example Starfarer",
  "url": "{\"id\":1,\"type\":\"movie\"}",
  "apiName": "SampleCine",
  "type": "Movie",
  "dataUrl": "{\"id\":1,\"type\":\"movie\",\"season\":null}",
  "posterUrl": "https://img.test/original/poster.jpg",
  "year": 2027,
  "plot": "A pilot is hurled into an adventure.",
  "score": {"data": 0},
  "tags": ["Science Fiction", "Adventure"],
  "duration": 0,
  "trailers": [{"extractorUrl": "https://video.test/watch?v=1", "referer": null, "raw": false, "headers": {}}],
  "recommendations": [
    {"name": "Example Prequel", "url": "{\"id\":2}", "apiName": "SampleCine", "type": "Movie",
     "posterUrl": "https://img.test/original/2.jpg", "year": null, "id": null, "quality": null,
     "posterHeaders": null, "score": null},
    {"name": "Example Sequel", "url": "{\"id\":3}", "apiName": "SampleCine", "type": "Movie",
     "posterUrl": "https://img.test/original/3.jpg", "year": null, "id": null, "quality": null,
     "posterHeaders": null, "score": null}
  ],
  "actors": [{"actor": {"name": "Sam Example", "image": "https://img.test/original/a.jpg"},
              "role": null, "roleString": "Pilot", "voiceActor": null}],
  "comingSoon": true,
  "syncData": {"": "{\"Imdb\":\"tt0000001\"}"},
  "posterHeaders": null,
  "backgroundPosterUrl": "https://img.test/original/background.jpg",
  "logoUrl": "https://img.test/w500/logo.png",
  "contentRating": null,
  "uniqueUrl": "{\"id\":1,\"type\":\"movie\"}",
  "rating": 0
}"#;

fn target(details: &LoadDetails) -> DetailsTarget {
    DetailsTarget {
        provider: "SampleCine".to_owned(),
        url: details.url.clone(),
        media_type: "Movie".to_owned(),
        ..DetailsTarget::default()
    }
}

/// Before the fix this panicked ("already borrowed: BorrowMutError"): the page's extras were
/// passed as `&ctx.session.borrow()...`, keeping that borrow for the whole call, and the logo and
/// recommendation posters borrow the session mutably. The app ended on every such title.
#[test]
fn a_title_with_a_logo_trailer_and_recommendations_opens_without_crashing() {
    let (bridge, fetcher) = bridge_with_recorder("announced_film");
    let details: LoadDetails = serde_json::from_str(ANNOUNCED_FILM).expect("load reply");
    let page = details_page(
        &bridge.ctx.services,
        target(&details),
        details,
        "fallback".to_owned(),
    );
    show_details(&bridge.ctx, &bridge.ui, page);

    let extras = bridge.ui.global::<TitlePageExtras>();
    assert_eq!(bridge.ui.get_details_title().as_str(), "Example Starfarer");
    assert!(
        extras.get_coming_soon(),
        "an announced film shows Coming soon"
    );
    assert!(
        !extras.get_has_trailer(),
        "the button waits for the trailer lookup"
    );
    assert_eq!(extras.get_recommendations().row_count(), 2);
    assert!(
        wait_for(|| fetcher.has_suffix("logo.png")),
        "the logo was requested through ArtworkLoader"
    );
}

/// The same page opened twice in a row (the viewer goes back and opens it again): the second
/// opening replaces the first's extras and borrows the session the same way.
#[test]
fn opening_the_same_title_again_shows_its_extras_once() {
    let (bridge, fetcher) = bridge_with_recorder("announced_film_twice");
    for _ in 0..2 {
        let details: LoadDetails = serde_json::from_str(ANNOUNCED_FILM).expect("load reply");
        let page = details_page(
            &bridge.ctx.services,
            target(&details),
            details,
            String::new(),
        );
        show_details(&bridge.ctx, &bridge.ui, page);
        assert!(wait_for(|| fetcher.has_suffix("logo.png")));
    }
    let extras = bridge.ui.global::<TitlePageExtras>();
    assert_eq!(extras.get_recommendations().row_count(), 2);
    assert!(fetcher.count_suffix("logo.png") >= 1);
}

fn announced_film_page(bridge: &TestBridge) -> crate::ui_events::DetailsPage {
    let details: LoadDetails = serde_json::from_str(ANNOUNCED_FILM).expect("load reply");
    details_page(
        &bridge.ctx.services,
        target(&details),
        details,
        String::new(),
    )
}

fn trailer_stream(url: &str) -> core_model::PlayableLink {
    core_model::PlayableLink {
        url: url.to_owned(),
        ..core_model::PlayableLink::default()
    }
}

/// T1: a page that lists a trailer shows no button until its streams are found, as the official
/// TV page (`resultPlayTrailer.isGone = extractedTrailerLinks.isEmpty()`).
#[test]
fn the_trailer_button_waits_for_streams_and_shows_only_when_some_play() {
    let bridge = TestBridge::new("trailer_button");
    show_details(&bridge.ctx, &bridge.ui, announced_film_page(&bridge));
    let extras = bridge.ui.global::<TitlePageExtras>();
    assert!(!extras.get_has_trailer(), "listed, not found yet");

    show_found_trailers(&bridge.ctx, &bridge.ui, Vec::new());
    assert!(!extras.get_has_trailer(), "nothing plays: no button");

    show_found_trailers(
        &bridge.ctx,
        &bridge.ui,
        vec![trailer_stream("https://v.test/t.mp4")],
    );
    assert!(extras.get_has_trailer());
    assert_eq!(bridge.ctx.session.borrow().details.trailer_streams.len(), 1);
}

/// T1 race: page A's lookup answers after page B is on screen (or after the page closed); the
/// answer is dropped, so B never offers A's trailer.
#[test]
fn a_late_trailer_answer_for_a_replaced_page_is_dropped() {
    let bridge = TestBridge::new("late_trailers");
    show_details(&bridge.ctx, &bridge.ui, announced_film_page(&bridge));
    // Stands for page A's lookup: issued while A was on screen.
    let page_a = bridge.ctx.issue_ticket(RequestKind::Trailers);
    show_details(&bridge.ctx, &bridge.ui, announced_film_page(&bridge));
    apply_late(&bridge, page_a);
    assert!(!bridge.ui.global::<TitlePageExtras>().get_has_trailer());
    assert!(bridge
        .ctx
        .session
        .borrow()
        .details
        .trailer_streams
        .is_empty());

    let before_close = bridge.ctx.issue_ticket(RequestKind::Trailers);
    crate::bridge::details_callbacks::close_details(&bridge.ctx);
    apply_late(&bridge, before_close);
    assert!(!bridge.ui.global::<TitlePageExtras>().get_has_trailer());
}

fn apply_late(bridge: &TestBridge, ticket: crate::request_tickets::Ticket) {
    crate::bridge::event_dispatch::apply_event_for_tests(
        &bridge.ctx,
        &bridge.ui,
        crate::ui_events::UiEvent::TrailersFound(
            ticket,
            vec![trailer_stream("https://v.test/a.mp4")],
        ),
    );
}

/// T5: with Settings > "Trailers" off, a page never looks for or offers trailers.
#[test]
fn trailers_switched_off_are_neither_looked_for_nor_offered() {
    let bridge = TestBridge::new("trailers_off");
    bridge
        .ctx
        .services
        .settings
        .set_show_trailers(false)
        .expect("saves");
    show_details(&bridge.ctx, &bridge.ui, announced_film_page(&bridge));
    // A lookup would have issued a Trailers ticket after this one; none was, so it is current.
    let stale_if_looked = bridge.ctx.issue_ticket(RequestKind::Trailers);
    assert!(bridge
        .ctx
        .session
        .borrow()
        .tickets
        .is_current(stale_if_looked));
    assert!(!bridge.ui.global::<TitlePageExtras>().get_has_trailer());
}
