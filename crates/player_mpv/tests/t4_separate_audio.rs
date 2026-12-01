//! T4: the real libmpv plays a video-only stream with its separate audio files: the first file is
//! added and selected, the others are offered, and a switch to another stream does not carry them.
//! A stream with audio of its own keeps playing it and only offers the files.
//! Run with `CS_LIBMPV_PATH=...\\libmpv-2.dll cargo test -p player_mpv --test t4_separate_audio -- --ignored`.
#![allow(clippy::expect_used, clippy::indexing_slicing, clippy::panic)] // test code: failing fast is the point

use std::time::{Duration, Instant};

use player_api::{AudioSource, MediaTrack, PlaybackRequest, TrackKind, VideoPlayer};
use player_mpv::{locate_libmpv, MpvPlayer, PlayerOptions};

/// A video with no audio of its own.
const VIDEO_ONLY: &str = "av://lavfi:testsrc=duration=30:size=160x90:rate=10";

/// A video with an audio track of its own (lavfi's labelled outputs).
const VIDEO_WITH_AUDIO: &str =
    "av://lavfi:testsrc=duration=30:size=160x90:rate=10[out0];sine=frequency=220:duration=30[out1]";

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

fn tone(frequency: u32) -> AudioSource {
    AudioSource {
        url: format!("av://lavfi:sine=frequency={frequency}:duration=30"),
        headers: Vec::new(),
    }
}

fn audio_tracks(player: &MpvPlayer) -> Vec<MediaTrack> {
    player
        .tracks()
        .into_iter()
        .filter(|track| track.kind == TrackKind::Audio)
        .collect()
}

fn wait_until(what: &str, condition: impl Fn() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(20);
    while !condition() {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(100));
    }
}

#[test]
#[ignore = "needs libmpv (set CS_LIBMPV_PATH)"]
fn a_video_only_stream_plays_its_first_audio_file_and_offers_the_rest() {
    let player = headless_player();
    player
        .play(&PlaybackRequest {
            url: VIDEO_ONLY.to_owned(),
            audio_files: vec![tone(440), tone(880)],
            ..PlaybackRequest::default()
        })
        .expect("plays");
    wait_until("both audio files", || audio_tracks(&player).len() == 2);
    let tracks = audio_tracks(&player);
    assert!(tracks[0].selected, "the first file plays: {tracks:?}");
    assert!(!tracks[1].selected);
    assert!(tracks[0].title.contains("Audio 1"), "{tracks:?}");
}

#[test]
#[ignore = "needs libmpv (set CS_LIBMPV_PATH)"]
fn a_stream_with_its_own_audio_keeps_it_and_offers_the_files() {
    let player = headless_player();
    player
        .play(&PlaybackRequest {
            url: VIDEO_WITH_AUDIO.to_owned(),
            audio_files: vec![tone(440)],
            ..PlaybackRequest::default()
        })
        .expect("plays");
    wait_until("the stream's audio and the file", || {
        audio_tracks(&player).len() == 2
    });
    let tracks = audio_tracks(&player);
    let own = tracks
        .iter()
        .find(|track| !track.external)
        .expect("own track");
    let added = tracks
        .iter()
        .find(|track| track.external)
        .expect("added file");
    assert!(
        own.selected,
        "the stream's own audio keeps playing: {tracks:?}"
    );
    assert!(!added.selected, "the file waits in the menu: {tracks:?}");
}

#[test]
#[ignore = "needs libmpv (set CS_LIBMPV_PATH)"]
fn the_next_stream_does_not_get_the_previous_streams_audio_files() {
    let player = headless_player();
    player
        .play(&PlaybackRequest {
            url: VIDEO_ONLY.to_owned(),
            audio_files: vec![tone(440)],
            ..PlaybackRequest::default()
        })
        .expect("plays");
    wait_until("the audio file", || audio_tracks(&player).len() == 1);
    player
        .play(&PlaybackRequest {
            url: VIDEO_ONLY.to_owned(),
            ..PlaybackRequest::default()
        })
        .expect("plays");
    wait_until("the second stream to load", || {
        player.status().duration_ms > 0 && audio_tracks(&player).is_empty()
    });
    std::thread::sleep(Duration::from_secs(1));
    assert!(audio_tracks(&player).is_empty(), "no audio carried over");
}
