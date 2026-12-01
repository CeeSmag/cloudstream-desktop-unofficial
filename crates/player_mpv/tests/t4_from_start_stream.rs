//! T4: a stream whose host ignores HTTP ranges (it always sends the whole file from byte 0), with
//! the real libmpv. `Seeking::WithinDownloaded` starts it at once from the beginning and reports
//! what is downloaded; `Seeking::Anywhere` reaches a start point by reading up to it (catching up).
//! Needs a local video of three seconds or more that plays without its end (`CS_FROM_START_VIDEO`:
//! Matroska/WebM or MPEG-TS; an MP4 whose index is at the end cannot load from such a host). Run with
//! `CS_LIBMPV_PATH=...\\libmpv-2.dll CS_FROM_START_VIDEO=... cargo test -p player_mpv --test
//! t4_from_start_stream -- --ignored`.
#![allow(clippy::expect_used, clippy::indexing_slicing, clippy::panic)] // test code: failing fast is the point

use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::sync::Arc;
use std::time::{Duration, Instant};

use player_api::{PlaybackRequest, PlaybackStatus, Seeking, StreamKind, VideoPlayer};
use player_mpv::{locate_libmpv, MpvPlayer, PlayerOptions};

/// Serves `body` to every request as `200` with its length, never as a part: the request's range
/// is ignored and no `Accept-Ranges` is sent, like the download host that started this.
fn serve_ignoring_ranges(body: Arc<Vec<u8>>) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let port = listener.local_addr().expect("address").port();
    std::thread::spawn(move || {
        while let Ok((stream, _)) = listener.accept() {
            let body = Arc::clone(&body);
            std::thread::spawn(move || {
                let mut reader = BufReader::new(stream);
                let mut line = String::new();
                while reader.read_line(&mut line).is_ok_and(|read| read > 2) {
                    line.clear();
                }
                let head = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: video/mp4\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let stream = reader.get_mut();
                let _ = stream.write_all(head.as_bytes());
                let _ = stream.write_all(&body);
            });
        }
    });
    format!("http://127.0.0.1:{port}/video.mp4")
}

fn headless_player() -> MpvPlayer {
    let library = locate_libmpv().expect("libmpv located");
    MpvPlayer::new(
        &library,
        &PlayerOptions {
            headless: true,
            ..PlayerOptions::default()
        },
    )
    .expect("player starts")
}

fn wait_for_status(
    player: &MpvPlayer,
    accept: impl Fn(&PlaybackStatus) -> bool,
    within: Duration,
) -> Option<PlaybackStatus> {
    let deadline = Instant::now() + within;
    while Instant::now() < deadline {
        let status = player.status();
        if accept(&status) {
            return Some(status);
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    None
}

fn video_served_without_ranges() -> String {
    let path = std::env::var("CS_FROM_START_VIDEO").expect("CS_FROM_START_VIDEO");
    let body = std::fs::read(path).expect("the video reads");
    serve_ignoring_ranges(Arc::new(body))
}

fn request(url: String, start_position_ms: i64, seeking: Seeking) -> PlaybackRequest {
    PlaybackRequest {
        url,
        kind: StreamKind::Video,
        title: "from start".to_owned(),
        start_position_ms,
        seeking,
        ..PlaybackRequest::default()
    }
}

#[test]
#[ignore = "needs libmpv (CS_LIBMPV_PATH) and a local video (CS_FROM_START_VIDEO)"]
fn a_stream_that_cant_skip_ahead_plays_from_the_start_and_reports_what_is_downloaded() {
    let player = headless_player();
    let url = video_served_without_ranges();
    player
        .play(&request(url, 0, Seeking::WithinDownloaded))
        .expect("loadfile accepted");
    let status = wait_for_status(
        &player,
        |status| status.position_ms > 1_000 && !status.downloaded.is_empty(),
        Duration::from_secs(20),
    )
    .expect("plays from the start and reports downloaded stretches");
    let first = status.downloaded[0];
    assert!(
        first.contains(status.position_ms),
        "the playing position is inside what is downloaded: {status:?}"
    );
}

#[test]
#[ignore = "needs libmpv (CS_LIBMPV_PATH) and a local video (CS_FROM_START_VIDEO)"]
fn a_stream_that_cant_skip_ahead_catches_up_to_a_start_point_by_reading_up_to_it() {
    let player = headless_player();
    let url = video_served_without_ranges();
    player
        .play(&request(url, 2_000, Seeking::Anywhere))
        .expect("loadfile accepted");
    let status = wait_for_status(
        &player,
        |status| status.position_ms >= 2_000,
        Duration::from_secs(30),
    );
    assert!(status.is_some(), "caught up to 0:02: {:?}", player.status());
}
