//! Opening a title page on the UI thread, against a real (headless) window and real services.
//!
//! The replies are shaped like real `load` replies (an announced film with a logo, a trailer and
//! recommended titles, as one provider sent it), with made-up names and `.test` hosts.

use core_model::LoadDetails;
use slint::{ComponentHandle, Model};

use super::show_details;
use crate::bridge::details_page::details_page;
use crate::bridge::session::DetailsTarget;
use crate::bridge::test_bridge::TestBridge;
use crate::TitlePageExtras;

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
    let bridge = TestBridge::new("announced_film");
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
    assert!(extras.get_has_trailer());
    assert_eq!(extras.get_recommendations().row_count(), 2);
    let session = bridge.ctx.session.borrow();
    assert!(
        session
            .details
            .ephemeral_urls
            .iter()
            .any(|url| url.ends_with("logo.png")),
        "the logo was asked for: {:?}",
        session.details.ephemeral_urls
    );
}

/// The same page opened twice in a row (the viewer goes back and opens it again): the second
/// opening replaces the first's extras and borrows the session the same way.
#[test]
fn opening_the_same_title_again_shows_its_extras_once() {
    let bridge = TestBridge::new("announced_film_twice");
    for _ in 0..2 {
        let details: LoadDetails = serde_json::from_str(ANNOUNCED_FILM).expect("load reply");
        let page = details_page(
            &bridge.ctx.services,
            target(&details),
            details,
            String::new(),
        );
        show_details(&bridge.ctx, &bridge.ui, page);
    }
    let extras = bridge.ui.global::<TitlePageExtras>();
    assert_eq!(extras.get_recommendations().row_count(), 2);
    let session = bridge.ctx.session.borrow();
    let logos = session
        .details
        .ephemeral_urls
        .iter()
        .filter(|url| url.ends_with("logo.png"))
        .count();
    assert_eq!(logos, 1, "the logo is remembered once");
}
