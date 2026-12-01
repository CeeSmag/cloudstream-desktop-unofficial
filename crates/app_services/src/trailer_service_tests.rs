use std::collections::HashMap;
use std::sync::{Arc, PoisonError};

use core_model::{PlayableLink, PlayableLinks, SubtitleTrack, Trailer};
use extension_api::GatewayError;

use super::*;
use crate::test_support::FakeGateway;

fn trailer(url: &str, is_raw: bool) -> Trailer {
    Trailer {
        extractor_url: url.to_owned(),
        referer: Some("https://site.test/".to_owned()),
        is_raw,
        headers: HashMap::from([("X-Trailer".to_owned(), "t".to_owned())]),
    }
}

fn found(urls: &[(&str, i32)]) -> Result<PlayableLinks, GatewayError> {
    Ok(PlayableLinks {
        success: true,
        links: urls
            .iter()
            .map(|(url, quality)| PlayableLink {
                url: (*url).to_owned(),
                quality: *quality,
                link_type: "VIDEO".to_owned(),
                ..PlayableLink::default()
            })
            .collect(),
        subtitles: vec![SubtitleTrack {
            lang: "English".to_owned(),
            url: "https://subs.test/en.vtt".to_owned(),
            headers: None,
        }],
    })
}

fn service(
    answers: Vec<(&str, Result<PlayableLinks, GatewayError>)>,
) -> (TrailerService, Arc<FakeGateway>) {
    let gateway = Arc::new(FakeGateway::default());
    *gateway
        .extract_by_url
        .lock()
        .unwrap_or_else(PoisonError::into_inner) = answers
        .into_iter()
        .map(|(url, answer)| (url.to_owned(), answer))
        .collect();
    (TrailerService::new(gateway.clone()), gateway)
}

fn urls(links: &PlayableLinks) -> Vec<&str> {
    links.links.iter().map(|link| link.url.as_str()).collect()
}

#[test]
fn first_playable_extracts_the_trailer_and_sorts_its_streams_best_first() {
    let (service, gateway) = service(vec![(
        "https://yt.test/a",
        found(&[("https://v/360", 360), ("https://v/1080", 1080)]),
    )]);
    let streams = service
        .first_playable(&[trailer("https://yt.test/a", false)])
        .expect("found");
    assert_eq!(urls(&streams), ["https://v/1080", "https://v/360"]);
    assert_eq!(streams.subtitles.len(), 1);
    let asked = gateway
        .extracted
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone();
    assert_eq!(
        asked,
        [(
            "https://yt.test/a".to_owned(),
            Some("https://site.test/".to_owned())
        )],
        "the extractors get the trailer's referer"
    );
}

#[test]
fn first_playable_raw_trailer_plays_its_own_address_when_no_extractor_matches() {
    let (service, _) = service(vec![(
        "https://cdn.test/t.m3u8?k=1",
        Ok(PlayableLinks::default()),
    )]);
    let streams = service
        .first_playable(&[trailer("https://cdn.test/t.m3u8?k=1", true)])
        .expect("raw trailer");
    let link = &streams.links[0];
    assert_eq!(link.url, "https://cdn.test/t.m3u8?k=1");
    assert_eq!(link.link_type, "M3U8", "type inferred from the address");
    assert_eq!(link.referer, "https://site.test/");
    assert_eq!(link.headers.get("X-Trailer").map(String::as_str), Some("t"));
}

#[test]
fn first_playable_raw_trailer_still_tries_the_extractors_first() {
    let (service, _) = service(vec![(
        "https://yt.test/raw",
        found(&[("https://v/extracted", 720)]),
    )]);
    let streams = service
        .first_playable(&[trailer("https://yt.test/raw", true)])
        .expect("found");
    assert_eq!(urls(&streams), ["https://v/extracted"]);
}

#[test]
fn first_playable_skips_trailers_that_fail_or_find_nothing() {
    let (service, _) = service(vec![
        (
            "https://yt.test/broken",
            Err(GatewayError::Transport("closed".to_owned())),
        ),
        ("https://yt.test/empty", Ok(PlayableLinks::default())),
        ("https://yt.test/good", found(&[("https://v/good", 720)])),
    ]);
    let streams = service
        .first_playable(&[
            trailer("https://yt.test/broken", false),
            trailer("https://yt.test/empty", false),
            trailer("https://yt.test/good", false),
        ])
        .expect("the third one plays");
    assert_eq!(urls(&streams), ["https://v/good"]);
}

#[test]
fn first_playable_looks_at_no_more_than_three_trailers() {
    let (service, gateway) = service(vec![("https://yt.test/4", found(&[("https://v/4", 720)]))]);
    let trailers: Vec<Trailer> = (1..=4)
        .map(|n| trailer(&format!("https://yt.test/{n}"), false))
        .collect();
    assert!(matches!(
        service.first_playable(&trailers),
        Err(ServiceError::NotFound(_))
    ));
    assert_eq!(
        gateway
            .extracted
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .len(),
        3
    );
}

#[test]
fn first_playable_without_trailers_is_not_found() {
    let (service, _) = service(Vec::new());
    assert!(matches!(
        service.first_playable(&[]),
        Err(ServiceError::NotFound(_))
    ));
}

#[test]
fn inferred_link_type_follows_the_address() {
    assert_eq!(inferred_link_type("https://h/a.M3U8#x"), "M3U8");
    assert_eq!(inferred_link_type("https://h/a.mpd?t=1"), "DASH");
    assert_eq!(inferred_link_type("https://h/watch?v=1"), "VIDEO");
}
