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

/// An extractor knew the address and found these streams.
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

/// An extractor knew the address but found nothing.
fn matched_empty() -> Result<PlayableLinks, GatewayError> {
    Ok(PlayableLinks {
        success: true,
        ..PlayableLinks::default()
    })
}

/// No extractor knows the address.
fn unmatched() -> Result<PlayableLinks, GatewayError> {
    Ok(PlayableLinks::default())
}

fn failed() -> Result<PlayableLinks, GatewayError> {
    Err(GatewayError::Transport("closed".to_owned()))
}

fn over(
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

fn urls(links: &[PlayableLink]) -> Vec<&str> {
    links.iter().map(|link| link.url.as_str()).collect()
}

fn asked(gateway: &FakeGateway) -> Vec<String> {
    let mut asked: Vec<String> = gateway
        .extracted
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .iter()
        .map(|(url, _)| url.clone())
        .collect();
    asked.sort();
    asked
}

#[test]
fn streams_extracts_with_the_trailers_referer_and_sorts_each_trailer_best_first() {
    let (service, gateway) = over(vec![(
        "https://yt.test/a",
        found(&[("https://v/360", 360), ("https://v/1080", 1080)]),
    )]);
    let streams = service.streams(&[trailer("https://yt.test/a", false)]);
    assert_eq!(urls(&streams), ["https://v/1080", "https://v/360"]);
    let referers: Vec<Option<String>> = gateway
        .extracted
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .iter()
        .map(|(_, referer)| referer.clone())
        .collect();
    assert_eq!(referers, [Some("https://site.test/".to_owned())]);
}

/// T2: the streams of every trailer that answered, in trailer order, so a broken stream falls
/// through to the next trailer.
#[test]
fn streams_offers_every_trailer_of_the_first_three_in_order() {
    let (service, _) = over(vec![
        ("https://yt.test/1", found(&[("https://v/1", 720)])),
        ("https://yt.test/2", matched_empty()),
        (
            "https://yt.test/3",
            found(&[("https://v/3a", 480), ("https://v/3b", 1080)]),
        ),
    ]);
    let streams = service.streams(&[
        trailer("https://yt.test/1", false),
        trailer("https://yt.test/2", false),
        trailer("https://yt.test/3", false),
    ]);
    assert_eq!(
        urls(&streams),
        ["https://v/1", "https://v/3b", "https://v/3a"]
    );
}

/// T3: the raw address plays only when no extractor knows it.
#[test]
fn a_raw_trailer_plays_its_own_address_only_when_no_extractor_knows_it() {
    let (service, _) = over(vec![("https://cdn.test/t.m3u8?k=1", unmatched())]);
    let streams = service.streams(&[trailer("https://cdn.test/t.m3u8?k=1", true)]);
    let link = streams.first().expect("the raw trailer");
    assert_eq!(link.url, "https://cdn.test/t.m3u8?k=1");
    assert_eq!(link.link_type, "M3U8", "type inferred from the address");
    assert_eq!(link.referer, "https://site.test/");
    assert_eq!(link.headers.get("X-Trailer").map(String::as_str), Some("t"));

    let (service, _) = over(vec![("https://yt.test/raw", matched_empty())]);
    assert!(
        service
            .streams(&[trailer("https://yt.test/raw", true)])
            .is_empty(),
        "an extractor knew it and found nothing: no fallback, as in the official app"
    );
}

/// T3: a failed extraction skips the trailer, even a raw one.
#[test]
fn a_failed_extraction_skips_the_trailer_even_when_it_is_raw() {
    let (service, _) = over(vec![
        ("https://yt.test/broken", failed()),
        ("https://yt.test/good", found(&[("https://v/good", 720)])),
    ]);
    let streams = service.streams(&[
        trailer("https://yt.test/broken", true),
        trailer("https://yt.test/good", false),
    ]);
    assert_eq!(urls(&streams), ["https://v/good"]);
}

/// Three answered (even with nothing): the fourth is never asked.
#[test]
fn streams_stops_once_three_trailers_answered() {
    let (service, gateway) = over(vec![
        ("https://yt.test/1", matched_empty()),
        ("https://yt.test/2", matched_empty()),
        ("https://yt.test/3", matched_empty()),
        ("https://yt.test/4", found(&[("https://v/4", 720)])),
    ]);
    let trailers: Vec<Trailer> = (1..=4)
        .map(|n| trailer(&format!("https://yt.test/{n}"), false))
        .collect();
    assert!(service.streams(&trailers).is_empty());
    assert_eq!(
        asked(&gateway),
        [
            "https://yt.test/1",
            "https://yt.test/2",
            "https://yt.test/3"
        ]
    );
}

/// A failed one does not count: the next three are tried.
#[test]
fn streams_tries_the_next_three_when_some_failed() {
    let (service, gateway) = over(vec![
        ("https://yt.test/1", failed()),
        ("https://yt.test/2", matched_empty()),
        ("https://yt.test/3", matched_empty()),
        ("https://yt.test/4", found(&[("https://v/4", 720)])),
    ]);
    let trailers: Vec<Trailer> = (1..=4)
        .map(|n| trailer(&format!("https://yt.test/{n}"), false))
        .collect();
    assert_eq!(urls(&service.streams(&trailers)), ["https://v/4"]);
    assert_eq!(asked(&gateway).len(), 4);
}

#[test]
fn streams_without_trailers_is_empty() {
    let (service, _) = over(Vec::new());
    let (streams, log) = log_capture::captured(|| service.streams(&[]));
    assert!(streams.is_empty());
    assert!(log.nothing_above(tracing::Level::INFO), "{}", log.text);
}

/// Trailers that all gave nothing (a broken extractor: YouTube once failed this way on every
/// title) leave the page without a button; that must show in the log, once.
#[test]
fn trailers_that_give_no_stream_are_warned_about_once() {
    let (service, _) = over(vec![
        ("https://yt.test/1", failed()),
        ("https://yt.test/2", matched_empty()),
    ]);
    let trailers = [
        trailer("https://yt.test/1", false),
        trailer("https://yt.test/2", false),
    ];
    let (streams, log) = log_capture::captured(|| service.streams(&trailers));
    assert!(streams.is_empty());
    assert_eq!(log.count(tracing::Level::WARN), 1, "{}", log.text);
    assert!(log.text.contains("none gave a stream"), "{}", log.text);
}

#[test]
fn trailers_that_play_are_not_warned_about() {
    let (service, _) = over(vec![("https://yt.test/a", found(&[("https://v/a", 720)]))]);
    let (streams, log) =
        log_capture::captured(|| service.streams(&[trailer("https://yt.test/a", false)]));
    assert_eq!(urls(&streams), ["https://v/a"]);
    assert!(log.nothing_above(tracing::Level::INFO), "{}", log.text);
}

#[test]
fn inferred_link_type_follows_the_address() {
    assert_eq!(inferred_link_type("https://h/a.M3U8#x"), "M3U8");
    assert_eq!(inferred_link_type("https://h/a.mpd?t=1"), "DASH");
    assert_eq!(inferred_link_type("https://h/watch?v=1"), "VIDEO");
}
