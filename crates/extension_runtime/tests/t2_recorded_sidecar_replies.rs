//! T2: replies the real sidecar gave (recorded from the SampleCine extension, then trimmed and
//! stripped of addresses) decoded through the gateway, so a change on either side of the protocol
//! that the Rust types cannot read fails here instead of in the app.
//!
//! The fixtures live in `tests/fixtures/sidecar_replies/`; `scripts/record_sidecar_replies.py` records
//! them again from the real sidecar (trimmed, with every address replaced by an `example.test` one).
#![allow(clippy::expect_used, clippy::indexing_slicing, clippy::panic)] // test code: failing fast is the point

use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use core_model::{
    DubStatus, LinkSearchCursor, MainPageEntry, PageAction, PageCommand, PageEvent, PlayableLink,
    ShowStatus,
};
use extension_api::{
    GatewayError, InterceptedBodyId, InterceptedRequest, ProviderGateway, VerifierJobId,
    VideoInterceptorId,
};
use extension_runtime::{RpcProviderGateway, RpcTransport};
use serde_json::Value;

/// Answers every call with the next recorded reply, in order, and remembers what was asked.
struct RecordedTransport {
    replies: Mutex<Vec<Value>>,
    asked: Arc<Mutex<Vec<(String, Value)>>>,
}

impl RecordedTransport {
    /// One reply: the whole fixture.
    fn replying_once(fixture: &str) -> Self {
        Self::replying_in_turn(vec![
            serde_json::from_str(fixture).expect("fixture is valid JSON")
        ])
    }

    /// A fixture that is a list of replies, answered one per call.
    fn replying_each(fixture: &str) -> Self {
        let replies: Vec<Value> = serde_json::from_str(fixture).expect("fixture is a list");
        Self::replying_in_turn(replies)
    }

    fn replying_in_turn(replies: Vec<Value>) -> Self {
        Self {
            replies: Mutex::new(replies.into_iter().rev().collect()),
            asked: Arc::default(),
        }
    }

    /// What the gateway asked, readable after the transport moved into the gateway.
    fn asked(&self) -> Arc<Mutex<Vec<(String, Value)>>> {
        Arc::clone(&self.asked)
    }
}

impl RpcTransport for RecordedTransport {
    fn call(&self, method: &str, params: Value, _timeout: Duration) -> Result<Value, GatewayError> {
        self.asked
            .lock()
            .expect("lock")
            .push((method.to_owned(), params));
        self.replies
            .lock()
            .expect("lock")
            .pop()
            .ok_or_else(|| GatewayError::Unavailable("no recorded reply left".to_owned()))
    }
}

const PROVIDERS: &str = include_str!("fixtures/sidecar_replies/load_extension.json");
const SEARCH: &str = include_str!("fixtures/sidecar_replies/search.json");
const MAIN_PAGE: &str = include_str!("fixtures/sidecar_replies/main_page.json");
const MOVIE: &str = include_str!("fixtures/sidecar_replies/load_movie.json");
const SERIES: &str = include_str!("fixtures/sidecar_replies/load_series.json");
const POLLS: &str = include_str!("fixtures/sidecar_replies/poll_link_search.json");
/// Recorded from a live-channel plugin (renamed `SampleLive`): one Home row per country.
const LIVE_MAIN_PAGE: &str = include_str!("fixtures/sidecar_replies/main_page_live.json");
const LIVE_CHANNEL: &str = include_str!("fixtures/sidecar_replies/load_live.json");
/// Written by the sidecar's own mapper in `LoadReplyContractTest` (Kotlin), which fails when the
/// sidecar's output changes; this file decodes the same bytes.
const ANIME_CONTRACT: &str =
    include_str!("../../../sidecar/cs-sidecar/src/test/resources/contract/load_anime_dub_sub.json");
/// Written by `LoadReplyContractTest` (Kotlin) for `AnimeSearchResponse` sub/dub badges and counts.
const ANIME_SEARCH_CONTRACT: &str = include_str!(
    "../../../sidecar/cs-sidecar/src/test/resources/contract/search_anime_dub_sub.json"
);
/// Written by `LinkReplyContractTest` (Kotlin), like [`ANIME_CONTRACT`].
const AUDIO_TRACKS_CONTRACT: &str = include_str!(
    "../../../sidecar/cs-sidecar/src/test/resources/contract/link_with_audio_tracks.json"
);
/// Written by `VideoInterceptionContractTest` (Kotlin), like [`ANIME_CONTRACT`].
const VIDEO_INTERCEPTION_CONTRACT: &str = include_str!(
    "../../../sidecar/cs-sidecar/src/test/resources/contract/video_interception_replies.json"
);

/// Written by `PluginPagesTest` (Kotlin), like [`ANIME_CONTRACT`].
const PAGE_ORDERS_CONTRACT: &str =
    include_str!("../../../sidecar/cs-sidecar/src/test/resources/contract/plugin_page_orders.json");
/// The other way around: what this side sends, and `PluginPagesTest` (Kotlin) understands.
const PAGE_EVENTS_CONTRACT: &str =
    include_str!("../../../sidecar/cs-sidecar/src/test/resources/contract/plugin_page_events.json");

fn gateway(transport: RecordedTransport) -> RpcProviderGateway<RecordedTransport> {
    RpcProviderGateway::new(transport)
}

#[test]
fn the_provider_list_of_an_extension_is_decoded() {
    let gateway = gateway(RecordedTransport::replying_once(PROVIDERS));
    let providers = gateway
        .load_extension(Path::new("SampleCine.cs3"), false)
        .expect("the recorded reply decodes");
    assert_eq!(providers.len(), 1);
    assert_eq!(providers[0].name, "SampleCine");
    assert_eq!(providers[0].main_page.len(), 3);
    assert_eq!(providers[0].main_page[0].name, "Top Movies");
}

#[test]
fn a_search_page_is_decoded_with_its_titles_and_kinds() {
    let gateway = gateway(RecordedTransport::replying_once(SEARCH));
    let page = gateway
        .search("SampleCine", "Spider-Man", 1)
        .expect("the recorded reply decodes");
    assert_eq!(page.items.len(), 3);
    assert_eq!(page.items[0].name, "Spider-Man: Brand New Day");
    assert_eq!(page.items[0].api_name, "SampleCine");
    assert!(!page.has_next);
}

#[test]
fn anime_search_contract_decodes_dub_status_and_episode_counts() {
    let gateway = gateway(RecordedTransport::replying_once(ANIME_SEARCH_CONTRACT));
    let page = gateway
        .search("SampleCine", "Sample Show", 1)
        .expect("the anime search contract decodes");
    assert!(page.has_next);
    assert_eq!(page.items.len(), 1);
    let item = &page.items[0];
    assert_eq!(item.name, "Sample Show");
    assert_eq!(item.dub_status, vec![DubStatus::Subbed, DubStatus::Dubbed]);
    assert_eq!(item.episodes.get(&DubStatus::Subbed), Some(&12));
    assert_eq!(item.episodes.get(&DubStatus::Dubbed), Some(&8));
}

#[test]
fn a_home_page_section_is_decoded_with_its_titles() {
    let gateway = gateway(RecordedTransport::replying_once(MAIN_PAGE));
    let entry = MainPageEntry {
        name: "Top Movies".to_owned(),
        data: "https://host.example.test/top".to_owned(),
        horizontal_images: false,
    };
    let page = gateway
        .main_page("SampleCine", 1, &entry)
        .expect("the recorded reply decodes")
        .expect("a page");
    assert_eq!(page.items[0].name, "Top Movies");
    assert_eq!(page.items[0].list.len(), 2);
    assert_eq!(page.items[0].list[0].name, "Obsession");
}

/// The live guide groups by these rows and tells channels apart by their `Live` type.
#[test]
fn a_live_home_page_keeps_its_rows_and_the_live_type_of_each_channel() {
    let gateway = gateway(RecordedTransport::replying_once(LIVE_MAIN_PAGE));
    let entry = MainPageEntry {
        name: "SampleLive".to_owned(),
        data: "https://host.example.test/list.m3u".to_owned(),
        horizontal_images: false,
    };
    let page = gateway
        .main_page("SampleLive", 1, &entry)
        .expect("the recorded reply decodes")
        .expect("a page");
    assert_eq!(page.items.len(), 2, "one row per country");
    for row in &page.items {
        assert!(!row.name.is_empty());
        for channel in &row.list {
            assert_eq!(channel.media_type.as_deref(), Some("Live"));
            assert!(channel.poster_url.is_some(), "the channel's logo");
        }
    }
}

/// A `LiveStreamLoadResponse`: the stream data is in `dataUrl`, there are no episodes and no
/// length, so the details page and the guide both play it like a single title.
#[test]
fn a_live_channel_is_decoded_with_its_stream_data_and_no_episodes() {
    let gateway = gateway(RecordedTransport::replying_once(LIVE_CHANNEL));
    let channel = gateway
        .load(
            "SampleLive",
            "https://host.example.test/list.m3u#Channel1.sa",
        )
        .expect("the recorded reply decodes")
        .expect("details");
    assert_eq!(channel.media_type.as_deref(), Some("Live"));
    assert_eq!(channel.data_url.as_deref(), Some("Channel1.sa"));
    assert!(channel.episodes.is_empty());
    assert_eq!(channel.duration, None);
    assert!(channel.plot.is_some_and(|plot| plot.contains("stream")));
}

#[test]
fn a_movie_is_decoded_with_its_stream_payload_rating_background_and_cast() {
    let gateway = gateway(RecordedTransport::replying_once(MOVIE));
    let movie = gateway
        .load("SampleCine", "{\"id\":\"tt22084616\",\"type\":\"movie\"}")
        .expect("the recorded reply decodes")
        .expect("details");
    assert_eq!(movie.name, "Spider-Man: Brand New Day");
    assert_eq!(movie.media_type.as_deref(), Some("Movie"));
    assert!(movie
        .data_url
        .is_some_and(|data| data.contains("tt22084616")));
    assert_eq!(movie.year, Some(2026));
    assert_eq!(movie.rating, Some(8000));
    assert!(movie.background_poster_url.is_some());
    assert!(movie.episodes.is_empty());
    assert_eq!(movie.actors.len(), 1);
    assert!(!movie.actors[0].name.is_empty());
}

/// The reply that once failed with "invalid type: map, expected a sequence": a series whose
/// episodes arrive grouped by language.
#[test]
fn a_series_with_episodes_grouped_by_language_is_decoded_into_one_list() {
    let gateway = gateway(RecordedTransport::replying_once(SERIES));
    let series = gateway
        .load("SampleCine", "{\"id\":\"tt18546730\",\"type\":\"series\"}")
        .expect("the recorded reply decodes")
        .expect("details");
    assert_eq!(series.name, "The Walking Dead: Dead City");
    assert_eq!(series.episodes.len(), 3);
    let numbers: Vec<(Option<i32>, Option<i32>)> = series
        .episodes
        .iter()
        .map(|episode| (episode.season, episode.episode))
        .collect();
    assert_eq!(
        numbers,
        [(Some(1), Some(1)), (Some(1), Some(2)), (Some(1), Some(3))]
    );
    assert!(series.episodes[0].data.contains("tt18546730"));
    assert!(series.episodes[0]
        .description
        .as_deref()
        .is_some_and(|text| text.contains("Maggie")));
    assert_eq!(
        series.tags,
        Some(vec!["Action".into(), "Adventure".into(), "Drama".into()])
    );
    assert_eq!(series.actors.len(), 2);
}

#[test]
fn an_anime_keeps_both_language_groups_in_provider_order() {
    let gateway = gateway(RecordedTransport::replying_once(ANIME_CONTRACT));
    let anime = gateway
        .load("SampleCine", "https://samplecine.example/show")
        .expect("the contract reply decodes")
        .expect("details");
    let groups: Vec<(&str, DubStatus)> = anime
        .episodes
        .iter()
        .map(|episode| (episode.data.as_str(), episode.dub))
        .collect();
    assert_eq!(
        groups,
        [
            ("sub-1", DubStatus::Subbed),
            ("sub-2", DubStatus::Subbed),
            ("dub-1", DubStatus::Dubbed)
        ]
    );
    let first = &anime.episodes[0];
    assert_eq!(first.date_ms, Some(1_687_150_800_000));
    assert_eq!(first.run_time_minutes, Some(24));
    assert!(first
        .score
        .is_some_and(|s| (s.out_of_ten() - 8.0).abs() < 1e-6));
    assert_eq!(anime.episodes[1].date_ms, None);
}

#[test]
fn an_anime_reply_carries_its_airing_schedule_and_season_names() {
    let anime = load_anime_contract();
    assert_eq!(anime.show_status, Some(ShowStatus::Ongoing));
    let airing = anime.next_airing.expect("next airing");
    assert_eq!(
        (airing.episode, airing.unix_time_secs, airing.season),
        (3, 1_767_225_600, Some(1))
    );
    assert_eq!(anime.season_names[0].name.as_deref(), Some("Arc One"));
}

#[test]
fn an_anime_reply_carries_its_page_artwork_trailers_and_recommendations() {
    let anime = load_anime_contract();
    assert_eq!(anime.content_rating.as_deref(), Some("TV-14"));
    assert!(anime.logo_url.is_some() && !anime.coming_soon);
    assert!(anime
        .poster_headers
        .is_some_and(|headers| headers.contains_key("Referer")));
    assert_eq!(anime.trailers.len(), 1);
    assert!(!anime.trailers[0].is_raw);
    assert_eq!(anime.recommendations[0].name, "Other Film");
    assert_eq!(anime.rating, Some(7500));
}

#[test]
fn a_video_only_stream_keeps_its_audio_files_and_their_own_headers() {
    let links = gateway(RecordedTransport::replying_once(AUDIO_TRACKS_CONTRACT))
        .extract("https://cdn.samplecine.example/video-only.mp4", None)
        .expect("the contract reply decodes");
    let link = &links.links[0];
    assert_eq!(link.headers.get("X-Video").map(String::as_str), Some("v"));
    assert_eq!(link.audio_tracks.len(), 2);
    let english = &link.audio_tracks[0];
    assert!(english.url.ends_with("audio-en.m4a"));
    assert_eq!(
        english
            .headers
            .as_ref()
            .and_then(|headers| headers.get("X-Audio"))
            .map(String::as_str),
        Some("a")
    );
    assert_eq!(link.audio_tracks[1].headers, None);
}

fn load_anime_contract() -> core_model::LoadDetails {
    gateway(RecordedTransport::replying_once(ANIME_CONTRACT))
        .load("SampleCine", "https://samplecine.example/show")
        .expect("the contract reply decodes")
        .expect("details")
}

#[test]
fn successive_link_search_updates_chain_their_cursors_and_carry_links_and_subtitles() {
    let gateway = gateway(RecordedTransport::replying_each(POLLS));
    let mut cursor = LinkSearchCursor::default();
    let (mut links, mut subtitles) = (0, 0);
    for _ in 0..5 {
        let update = gateway
            .poll_link_search("search-id", cursor, Duration::from_millis(1))
            .expect("the recorded update decodes");
        links += update.links.len();
        subtitles += update.subtitles.len();
        assert_eq!(
            update.cursor(),
            LinkSearchCursor {
                links: cursor.links + update.links.len(),
                subtitles: cursor.subtitles + update.subtitles.len()
            },
            "the next cursor must continue where this update ended"
        );
        cursor = update.cursor();
        assert!(!update.done, "the recorded search was still running");
    }
    assert_eq!(links, 11);
    assert_eq!(subtitles, 1);
}

#[test]
fn a_recorded_stream_keeps_its_kind_quality_referer_and_headers() {
    let transport = RecordedTransport::replying_each(POLLS);
    let asked = transport.asked();
    let gateway = gateway(transport);
    let first = gateway
        .poll_link_search("search-id", LinkSearchCursor::default(), Duration::ZERO)
        .expect("the recorded update decodes");
    let link = &first.links[0];
    assert_eq!(link.link_type, "M3U8");
    assert_eq!(link.quality, 1080);
    assert!(link.url.ends_with(".m3u8"));
    assert!(!link.referer.is_empty());
    assert!(link.headers.is_empty());
    let calls = asked.lock().expect("lock");
    assert_eq!(calls[0].0, "poll_link_search");
    assert_eq!(calls[0].1["id"], "search-id");
    assert_eq!(calls[0].1["fromLink"], 0);
}

#[test]
fn a_recorded_subtitle_keeps_its_language_and_address() {
    let gateway = gateway(RecordedTransport::replying_each(POLLS));
    let mut found = None;
    for _ in 0..5 {
        let update = gateway
            .poll_link_search("search-id", LinkSearchCursor::default(), Duration::ZERO)
            .expect("the recorded update decodes");
        found = found.or_else(|| update.subtitles.into_iter().next());
    }
    let subtitle = found.expect("one of the recorded updates carried a subtitle");
    assert_eq!(subtitle.lang, "English");
    assert!(subtitle.url.ends_with(".srt"));
}

#[test]
fn video_interception_contract_replies_decode_through_gateway() {
    let fixture: Value =
        serde_json::from_str(VIDEO_INTERCEPTION_CONTRACT).expect("valid contract JSON");
    let gateway = gateway(RecordedTransport::replying_in_turn(vec![
        fixture["opened"].clone(),
        fixture["head"].clone(),
        fixture["chunk"].clone(),
        fixture["eofChunk"].clone(),
        Value::Null,
        Value::Null,
        fixture["verifier"].clone(),
        Value::Null,
    ]));
    let link = PlayableLink {
        source: "SampleCine".to_owned(),
        url: "https://cdn.example/master.m3u8".to_owned(),
        extractor_data: Some("tok".to_owned()),
        ..PlayableLink::default()
    };
    assert_interceptor_contract(&gateway, &link);
    let vj = gateway
        .start_verifier_job(&link)
        .expect("start")
        .expect("id");
    assert_eq!(vj, VerifierJobId("vj-contract-1".to_owned()));
    gateway.cancel_verifier_job(&vj).expect("cancel verifier");
}

fn assert_interceptor_contract(
    gateway: &RpcProviderGateway<RecordedTransport>,
    link: &PlayableLink,
) {
    let vi = gateway
        .open_video_interceptor(link)
        .expect("open")
        .expect("id");
    assert_eq!(vi, VideoInterceptorId("vi-contract-1".to_owned()));
    let req = InterceptedRequest {
        url: "https://cdn.example/master.m3u8".to_owned(),
        headers: vec![("X-Test".to_owned(), "1".to_owned())],
        range: Some("bytes=0-15".to_owned()),
    };
    let head = gateway.intercepted_fetch(&vi, &req).expect("fetch");
    assert_eq!(head.status, 206);
    assert_eq!(head.body_id, InterceptedBodyId("vb-contract-1".to_owned()));
    assert_eq!(head.headers.len(), 2);
    let chunk = gateway
        .read_intercepted_body(&head.body_id, 4096)
        .expect("chunk");
    assert_eq!(chunk.bytes, b"#EXTM3U\n");
    assert!(!chunk.eof);
    let eof = gateway
        .read_intercepted_body(&head.body_id, 4096)
        .expect("eof");
    assert!(eof.bytes.is_empty() && eof.eof);
    gateway
        .close_intercepted_body(&head.body_id)
        .expect("close body");
    gateway.close_video_interceptor(&vi).expect("close vi");
}

#[test]
fn what_a_plugin_asks_of_its_web_pages_is_decoded() {
    let gateway = gateway(RecordedTransport::replying_once(PAGE_ORDERS_CONTRACT));
    let update = gateway
        .poll_settings_ui("ui-1")
        .expect("the contract reply decodes");
    let kinds: Vec<&str> = update
        .pages
        .iter()
        .map(|command| match command {
            PageCommand::SetCookie { cookie, .. } if cookie.secure => "secure cookie",
            PageCommand::Expose { methods, .. } if methods.len() == 2 => "object",
            PageCommand::Load { settings, .. } if settings.opens_windows => "load",
            PageCommand::Evaluate { call: 0, .. } => "script without an answer",
            PageCommand::Act {
                action: PageAction::Back,
                ..
            } => "back",
            PageCommand::ShowHtml { .. } => "own page",
            PageCommand::ClearCookies { revision: 2 } => "no cookies",
            PageCommand::ClearStorage => "no storage",
            PageCommand::Close { page: 1 } => "close",
            _ => "something else",
        })
        .collect();
    assert_eq!(
        kinds,
        [
            "secure cookie",
            "object",
            "load",
            "script without an answer",
            "back",
            "own page",
            "no cookies",
            "no storage",
            "close"
        ]
    );
    let view = update.page_view.expect("a view");
    assert_eq!((view.page, view.x, view.width), (1, 100, 200));
    assert!((view.zoom - 1.5).abs() < f32::EPSILON);
}

#[test]
fn what_the_browser_tells_is_written_as_the_sidecar_reads_it() {
    let contract: serde_json::Value =
        serde_json::from_str(PAGE_EVENTS_CONTRACT).expect("the contract is JSON");
    let events: Vec<PageEvent> =
        serde_json::from_value(contract.clone()).expect("the contract reads as events");
    let written = serde_json::to_value(&events).expect("events are written");
    assert_eq!(written, contract);
}
