//! T4: real libmpv presents on a surface of its own, and goes on in memory when that is given up.
//! Takes about 5 s. Run with `CS_LIBMPV_PATH=...\\libmpv-2.dll CS_BENCH_VIDEO=<a clip of 10 s or
//! more> cargo test -p player_mpv --test t4_direct_output -- --ignored`.
#![cfg(windows)]
#![allow(clippy::expect_used, clippy::panic)] // test code: failing fast is the point

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use player_api::{PlaybackRequest, PlaybackState, VideoPlayer};
use player_mpv::{locate_libmpv, MpvPlayer, PlayerOptions};

/// How long anything here may take.
const LIMIT: Duration = Duration::from_secs(10);

fn wait_for(what: &str, is_true: impl Fn() -> bool) {
    let deadline = Instant::now() + LIMIT;
    while !is_true() {
        assert!(Instant::now() < deadline, "not in time: {what}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn player(program_cache: Option<PathBuf>) -> MpvPlayer {
    player_with(&Arc::new(AtomicBool::new(true)), program_cache)
}

/// A player of an app whose switch for direct video is `switch`.
fn player_with(switch: &Arc<AtomicBool>, program_cache: Option<PathBuf>) -> MpvPlayer {
    let library = locate_libmpv().expect("libmpv located");
    let options = PlayerOptions {
        embedded: true,
        direct_output: Arc::clone(switch),
        program_cache,
        ..PlayerOptions::default()
    };
    MpvPlayer::new(&library, &options).expect("player starts")
}

fn clip() -> PlaybackRequest {
    PlaybackRequest {
        url: std::env::var("CS_BENCH_VIDEO").expect("CS_BENCH_VIDEO names a clip"),
        title: "test".to_owned(),
        ..PlaybackRequest::default()
    }
}

#[test]
#[ignore = "needs libmpv, a clip and a graphics card"]
fn the_surface_stays_the_same_while_the_window_changes_and_videos_follow_each_other() {
    let player = player(None);
    let surface = || player.direct_target().and_then(|target| target.surface());
    wait_for("the surface, before any video", || surface().is_some());
    for (width, height) in [(1280, 720), (1920, 1080)] {
        player.set_surface_size(width, height);
        player.play(&clip()).expect("plays");
        wait_for("the video", || player.status().position_ms > 300);
        assert!(surface().is_some());
        assert!(player.latest_frame(0).is_none(), "no copy in memory");
        player.stop().expect("stops");
    }
    assert!(surface().is_some(), "it is kept between videos");
}

#[test]
#[ignore = "needs libmpv, a clip and a graphics card"]
fn the_compiled_programs_are_kept_for_the_next_run() {
    let folder = std::env::temp_dir().join(format!("cs_player_programs_{}", std::process::id()));
    let player = player(Some(folder.clone()));
    player.set_surface_size(1280, 720);
    player.play(&clip()).expect("plays");
    wait_for("the video", || player.status().position_ms > 300);
    drop(player);
    let kept = std::fs::read_dir(&folder)
        .expect("the folder is made")
        .count();
    assert!(kept > 0, "nothing was kept");
    std::fs::remove_dir_all(folder).expect("cleaned");
}

#[test]
#[ignore = "needs libmpv, a clip and a graphics card"]
fn a_surface_given_up_during_a_video_lets_it_go_on_in_memory_where_it_was() {
    let switch = Arc::new(AtomicBool::new(true));
    let player = player_with(&switch, None);
    player.set_surface_size(640, 360);
    player.play(&clip()).expect("plays");
    wait_for("two seconds of video", || {
        player.status().position_ms > 2_000
    });

    let target = player.direct_target().expect("direct video");
    target.give_up("the test says so");
    assert!(player.direct_target().is_none());
    wait_for("a picture in memory", || player.latest_frame(0).is_some());
    wait_for("the video to go on", || {
        let status = player.status();
        status.state == PlaybackState::Playing && status.position_ms > 2_000
    });
    let position_ms = player.status().position_ms;
    assert!(
        position_ms < 6_000,
        "not from the start, not far off: {position_ms}"
    );

    assert!(
        !switch.load(Ordering::SeqCst),
        "off for the app's next players"
    );
    drop(player);
    let next = player_with(&switch, None);
    next.set_surface_size(640, 360);
    next.play(&clip()).expect("plays");
    assert!(next.direct_target().is_none(), "not tried again");
    wait_for("the next video, in memory", || {
        next.latest_frame(0).is_some()
    });
}
