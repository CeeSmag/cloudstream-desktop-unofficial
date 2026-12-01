//! The router's notices: audio files left out are reported once, for the stream that lost them,
//! and never under the stream after it (race tests, RULES.md §9).

use std::sync::{Arc, Barrier};

use app_services::RequestRouter;
use player_api::{AudioSource, PlaybackRequest, PlayerNotice, StreamKind};

use super::{notices_for, StreamProxyRouter};

fn audio(url: &str, headers: &[(&str, &str)]) -> AudioSource {
    AudioSource {
        url: url.to_owned(),
        headers: headers
            .iter()
            .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
            .collect(),
    }
}

fn video(files: Vec<AudioSource>) -> PlaybackRequest {
    PlaybackRequest {
        url: "https://h.test/v.mp4".to_owned(),
        kind: StreamKind::Video,
        audio_files: files,
        ..PlaybackRequest::default()
    }
}

/// A group the proxy refuses (an audio file it cannot fetch): it plays directly and every file
/// that needs headers is left out; `left_out` of them.
fn refused(left_out: usize) -> PlaybackRequest {
    let mut files: Vec<AudioSource> = (0..left_out)
        .map(|n| audio(&format!("file:///C:/{n}.m4a"), &[("X", "y")]))
        .collect();
    files.push(audio("https://h.test/kept.m4a", &[]));
    video(files)
}

fn left_out(count: usize) -> Vec<PlayerNotice> {
    vec![PlayerNotice::AudioFilesLeftOut { count }]
}

#[test]
fn notices_for_counts_the_files_that_did_not_reach_the_player() {
    let request = video(vec![
        audio("https://h.test/a", &[]),
        audio("https://h.test/b", &[]),
    ]);
    assert!(notices_for(&request, &request).is_empty());
    assert_eq!(notices_for(&request, &video(Vec::new())), left_out(2));
}

#[test]
fn a_left_out_file_is_reported_once() {
    let router = StreamProxyRouter::new(|| true);
    let routed = router.route(&refused(1));
    assert_eq!(
        routed.audio_files.len(),
        1,
        "only the file without headers stays"
    );
    assert_eq!(router.take_notices(), left_out(1));
    assert!(router.take_notices().is_empty(), "handed out once");
    router.release();
}

/// Deterministic interleaving: the screen had not taken the first stream's notice when the next
/// stream was routed. Appending would show it under the second stream, which lost nothing.
#[test]
fn the_next_stream_replaces_a_notice_the_screen_had_not_taken() {
    let router = StreamProxyRouter::new(|| true);
    router.route(&refused(2));
    router.route(&video(vec![audio("https://h.test/a.m4a", &[])]));
    assert!(router.take_notices().is_empty());
    router.route(&refused(1));
    router.route(&refused(3));
    assert_eq!(
        router.take_notices(),
        left_out(3),
        "only the newest stream's"
    );
    router.release();
}

/// Streams routed from several threads while the screen takes notices: what the screen gets is
/// always the notice of one stream, never a pile of several, and never a count no stream had.
#[test]
fn concurrent_routes_and_takes_hand_out_one_streams_notice_at_a_time() {
    const ROUTERS: usize = 4;
    const ROUNDS: usize = 60;
    let router = Arc::new(StreamProxyRouter::new(|| true));
    let start = Arc::new(Barrier::new(ROUTERS + 1));
    let workers: Vec<_> = (0..ROUTERS)
        .map(|worker| {
            let router = Arc::clone(&router);
            let start = Arc::clone(&start);
            std::thread::spawn(move || {
                start.wait();
                for round in 0..ROUNDS {
                    router.route(&refused(1 + (worker + round) % 3));
                }
            })
        })
        .collect();
    start.wait();
    let mut taken = Vec::new();
    for _ in 0..ROUTERS * ROUNDS {
        taken.push(router.take_notices());
    }
    for worker in workers {
        worker.join().expect("router thread");
    }
    taken.push(router.take_notices());
    for notices in &taken {
        assert!(
            notices.len() <= 1,
            "notices of several streams: {notices:?}"
        );
        if let Some(PlayerNotice::AudioFilesLeftOut { count }) = notices.first() {
            assert!((1..=3).contains(count), "count {count}");
        }
    }
    assert!(taken.iter().any(|notices| !notices.is_empty()));
    router.release();
}
