//! T4: the real libmpv and a stream that has no sound, and what it says about a stream's length:
//! the viewer hears of a silent stream once, never of one whose sound comes from a separate file,
//! and a length that only follows the reading never passes for the length of the stream.
//! Run with `CS_LIBMPV_PATH=...\\libmpv-2.dll cargo test -p player_mpv --test t4_stream_without_sound -- --ignored`.
#![allow(clippy::expect_used, clippy::panic)] // test code: failing fast is the point

use std::time::{Duration, Instant};

use player_api::{
    AudioSource, PlaybackRequest, PlaybackState, PlaybackStatus, PlayerNotice, VideoPlayer,
};
use player_mpv::{locate_libmpv, MpvPlayer, PlayerOptions};

const SILENT: &str = "av://lavfi:testsrc=duration=30:size=160x90:rate=10";
const WITH_SOUND: &str =
    "av://lavfi:testsrc=duration=30:size=160x90:rate=10[out0];sine=frequency=220:duration=30[out1]";
/// Never says how long it is, and never ends.
const ENDLESS: &str = "av://lavfi:testsrc=size=160x90:rate=10";
/// How long a stream is watched before "nothing was said" counts.
const WATCHED: Duration = Duration::from_secs(6);

fn headless_player() -> MpvPlayer {
    let library = locate_libmpv().expect("libmpv located");
    let options = PlayerOptions {
        headless: true,
        ..PlayerOptions::default()
    };
    MpvPlayer::new(&library, &options).expect("player starts")
}

fn play(player: &MpvPlayer, url: &str, audio: Option<&str>) {
    let audio_files = audio.map(|url| AudioSource {
        url: url.to_owned(),
        headers: Vec::new(),
    });
    let request = PlaybackRequest {
        url: url.to_owned(),
        audio_files: audio_files.into_iter().collect(),
        ..PlaybackRequest::default()
    };
    player.play(&request).expect("plays");
}

/// Everything the player says about the stream within [`WATCHED`].
fn notices(player: &MpvPlayer) -> Vec<PlayerNotice> {
    let until = Instant::now() + WATCHED;
    let mut told = Vec::new();
    while Instant::now() < until {
        told.extend(player.take_notices());
        std::thread::sleep(Duration::from_millis(100));
    }
    told
}

fn status_when(player: &MpvPlayer, what: impl Fn(&PlaybackStatus) -> bool) -> PlaybackStatus {
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        let status = player.status();
        if what(&status) {
            return status;
        }
        assert!(Instant::now() < deadline, "timed out at {status:?}");
        std::thread::sleep(Duration::from_millis(50));
    }
}

#[test]
#[ignore = "needs libmpv (set CS_LIBMPV_PATH)"]
fn a_stream_without_sound_is_told_once_and_so_is_the_next_one() {
    let player = headless_player();
    for _ in 0..2 {
        play(&player, SILENT, None);
        assert_eq!(notices(&player), [PlayerNotice::NoSound]);
    }
    play(&player, WITH_SOUND, None);
    assert_eq!(notices(&player), []);
}

#[test]
#[ignore = "needs libmpv (set CS_LIBMPV_PATH)"]
fn a_separate_audio_file_counts_as_sound_unless_it_cannot_be_added() {
    let player = headless_player();
    let tone = "av://lavfi:sine=frequency=440:duration=30";
    play(&player, SILENT, Some(tone));
    assert_eq!(notices(&player), []);
    let missing = std::env::temp_dir().join("cs_no_such_audio_file.m4a");
    play(&player, SILENT, Some(&missing.to_string_lossy()));
    assert_eq!(notices(&player), [PlayerNotice::NoSound]);
}

#[test]
#[ignore = "needs libmpv (set CS_LIBMPV_PATH)"]
fn a_length_is_told_only_when_it_cannot_grow_any_more() {
    let player = headless_player();
    play(&player, ENDLESS, None);
    let until = Instant::now() + WATCHED;
    while Instant::now() < until {
        let status = player.status();
        assert_eq!(status.whole_length_ms(), None, "{status:?}");
        std::thread::sleep(Duration::from_millis(50));
    }
    play(&player, SILENT, None);
    let known = status_when(&player, |status| status.whole_length_ms().is_some());
    let length_ms = known.whole_length_ms().unwrap_or_default();
    assert!((29_000..=31_000).contains(&length_ms), "{known:?}");
}

/// A video file of `seconds` without sound that says how long it is (raw YUV4MPEG2 pictures).
fn video_file(name: &str, seconds: usize) -> std::path::PathBuf {
    const RATE: usize = 10;
    const PICTURE: usize = 64 * 36 * 3 / 2;
    let mut bytes = b"YUV4MPEG2 W64 H36 F10:1 Ip A1:1 C420jpeg\n".to_vec();
    for shade in 0..RATE * seconds {
        bytes.extend(b"FRAME\n");
        bytes.resize(bytes.len() + PICTURE, (shade % 200) as u8);
    }
    let path = std::env::temp_dir().join(format!("{name}_{}.y4m", std::process::id()));
    std::fs::write(&path, bytes).expect("written");
    path
}

/// A clip never ends "watched" when it is opened at the place an episode was left at: mpv says
/// that there is nothing to play, and the app goes on to another source at that place.
#[test]
#[ignore = "needs libmpv (set CS_LIBMPV_PATH)"]
fn a_clip_opened_past_its_end_fails_and_from_the_start_tells_its_length() {
    let player = headless_player();
    let clip = video_file("cs_past_its_end", 22);
    let from = |start_position_ms| PlaybackRequest {
        url: clip.to_string_lossy().into_owned(),
        start_position_ms,
        ..PlaybackRequest::default()
    };
    player.play(&from(2_400_000)).expect("plays");
    let over = status_when(&player, |status| {
        matches!(status.state, PlaybackState::Failed(_))
    });
    assert_eq!(over.position_ms, 0, "it has no place to store: {over:?}");
    let PlaybackState::Failed(reason) = &over.state else {
        panic!("{over:?}");
    };
    assert!(reason.contains("too short"), "{reason}");
    player.play(&from(0)).expect("plays");
    let playing = status_when(&player, |status| status.whole_length_ms().is_some());
    let _ = std::fs::remove_file(&clip);
    assert_eq!(playing.whole_length_ms(), Some(22_000), "{playing:?}");
}
