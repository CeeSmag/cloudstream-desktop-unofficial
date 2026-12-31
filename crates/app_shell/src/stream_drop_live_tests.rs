//! T4: the connection drops while the real libmpv plays, and comes back.
//!
//! Needs libmpv and a folder of clips of a few minutes: `ts/index.m3u8` and `fmp4/index.m3u8`
//! (complete playlists with pieces of 4 s), `master.m3u8` (`ts` with a second sound), `film.mkv`,
//! its first tenth as `cut_film.mkv`, and `one.srt` / `two.srt`:
//! `CS_LIBMPV_PATH=...\libmpv-2.dll CS_DROP_CLIPS=...\clips cargo test -p app_shell --lib -- --ignored drop --nocapture`
#![allow(clippy::print_stdout)] // the numbers are worth seeing

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use app_services::{has_ended_early, RoutedPlayer};
use player_api::{
    CacheLimits, PlaybackRequest, PlaybackState, PlaybackStatus, StreamKind, SubtitleSource,
    TrackKind, VideoPlayer,
};
use player_mpv::{locate_libmpv, MpvPlayer, PlayerOptions};

use crate::dropping_host::{Bad, DroppingHost};
use crate::stream_proxy_router::StreamProxyRouter;

/// How often the player is looked at.
const LOOK_EVERY: Duration = Duration::from_millis(50);

fn clips() -> PathBuf {
    std::env::var_os("CS_DROP_CLIPS")
        .map(PathBuf::from)
        .expect("CS_DROP_CLIPS names the folder with the clips")
}

/// A player without a window or sound behind the stream proxy, as the app builds it.
fn player(ahead_bytes: u64) -> RoutedPlayer {
    let _ = tracing_subscriber::fmt()
        .with_env_filter("stream_proxy=info,app_services=info,player_mpv=warn")
        .with_test_writer()
        .try_init();
    let options = PlayerOptions {
        headless: true,
        ..PlayerOptions::default()
    };
    let library = locate_libmpv().expect("libmpv located");
    let mpv = MpvPlayer::new(&library, &options).expect("player starts");
    let limits = CacheLimits {
        ahead_bytes,
        behind_bytes: 16 << 20,
    };
    mpv.set_cache_limits(limits).expect("limits");
    RoutedPlayer::new(Arc::new(mpv), Arc::new(StreamProxyRouter::new(|| true)))
}

/// What a viewer would have noticed.
#[derive(Debug, Default)]
struct Noticed {
    waited: Duration,
    jumps: Vec<(i64, i64)>,
    state: Option<PlaybackState>,
    position_ms: i64,
}

/// Watches the player for `time`.
fn watch(player: &dyn VideoPlayer, time: Duration) -> Noticed {
    let mut noticed = Noticed::default();
    let until = Instant::now() + time;
    let mut last_ms = player.status().position_ms;
    while Instant::now() < until {
        std::thread::sleep(LOOK_EVERY);
        let status = player.status();
        if status.is_buffering || status.state != PlaybackState::Playing {
            noticed.waited += LOOK_EVERY;
        }
        if (status.position_ms - last_ms).abs() > 1_000 {
            noticed.jumps.push((last_ms, status.position_ms));
        }
        last_ms = status.position_ms;
        noticed.state = Some(status.state);
    }
    noticed.position_ms = last_ms;
    noticed
}

fn wait_until_playing(player: &dyn VideoPlayer, position_ms: i64) {
    let deadline = Instant::now() + Duration::from_secs(20);
    while player.status().position_ms < position_ms {
        assert!(
            Instant::now() < deadline,
            "it does not play: {:?}",
            player.status()
        );
        std::thread::sleep(LOOK_EVERY);
    }
}

/// Plays `path` for a while, with the connection gone for `drop`.
fn play_through_a_drop(path: &str, ahead_bytes: u64, drop: Duration) -> Noticed {
    let host = DroppingHost::serving(clips());
    let player = player(ahead_bytes);
    player
        .play(&PlaybackRequest {
            url: host.url(path),
            kind: StreamKind::Hls,
            ..PlaybackRequest::default()
        })
        .expect("accepted");
    wait_until_playing(&player, 3_000);
    host.drop_line();
    let during = watch(&player, drop);
    host.come_back();
    // Past everything that was in the buffer when the connection went.
    let after = watch(&player, Duration::from_secs(20));
    println!("{path}: during {during:?}, after {after:?}");
    player.stop().expect("stops");
    Noticed {
        waited: during.waited + after.waited,
        jumps: [during.jumps, after.jumps].concat(),
        ..after
    }
}

fn assert_unnoticed(noticed: &Noticed) {
    assert_eq!(noticed.state, Some(PlaybackState::Playing));
    assert!(noticed.jumps.is_empty(), "a hole: {:?}", noticed.jumps);
    assert!(noticed.waited < Duration::from_millis(200), "{noticed:?}");
}

#[test]
#[ignore = "needs libmpv (CS_LIBMPV_PATH) and clips (CS_DROP_CLIPS)"]
fn a_drop_of_12_seconds_goes_unnoticed_in_a_ts_stream() {
    assert_unnoticed(&play_through_a_drop(
        "ts/index.m3u8",
        64 << 20,
        Duration::from_secs(12),
    ));
}

#[test]
#[ignore = "needs libmpv (CS_LIBMPV_PATH) and clips (CS_DROP_CLIPS)"]
fn a_drop_of_12_seconds_goes_unnoticed_in_a_fragmented_mp4_stream() {
    assert_unnoticed(&play_through_a_drop(
        "fmp4/index.m3u8",
        64 << 20,
        Duration::from_secs(12),
    ));
}

/// The viewer waits, but misses nothing.
#[test]
#[ignore = "needs libmpv (CS_LIBMPV_PATH) and clips (CS_DROP_CLIPS)"]
fn a_drop_longer_than_a_small_buffer_only_waits() {
    let noticed = play_through_a_drop("ts/index.m3u8", 2_000_000, Duration::from_secs(18));
    assert_eq!(noticed.state, Some(PlaybackState::Playing));
    assert!(noticed.jumps.is_empty(), "a hole: {:?}", noticed.jumps);
    assert!(noticed.waited > Duration::from_secs(2), "{noticed:?}");
}

/// Waits until the stream is over and returns what the player says then.
fn wait_for_the_end(player: &dyn VideoPlayer, within: Duration) -> PlaybackStatus {
    let deadline = Instant::now() + within;
    loop {
        let status = player.status();
        if matches!(
            status.state,
            PlaybackState::Ended | PlaybackState::Failed(_)
        ) {
            return status;
        }
        assert!(Instant::now() < deadline, "no end: {status:?}");
        std::thread::sleep(LOOK_EVERY);
    }
}

fn once_more(request: &PlaybackRequest, broke_off: &PlaybackStatus) -> PlaybackRequest {
    PlaybackRequest {
        start_position_ms: broke_off.position_ms,
        is_reopened: true,
        ..request.clone()
    }
}

fn selected(player: &dyn VideoPlayer, kind: TrackKind) -> Option<i64> {
    let tracks = player.tracks();
    let mut of_kind = tracks.iter().filter(|track| track.kind == kind);
    of_kind.find(|track| track.selected).map(|track| track.id)
}

fn srt(name: &str) -> SubtitleSource {
    SubtitleSource {
        url: clips().join(name).to_string_lossy().into_owned(),
        language: "English".to_owned(),
    }
}

/// A plain file goes to the player directly, whose own client gives up at once: it plays what it
/// has and says the film ended. Opened again, it goes on there with the viewer's subtitle, and
/// paused if they paused it meanwhile.
#[test]
#[ignore = "needs libmpv (CS_LIBMPV_PATH) and clips (CS_DROP_CLIPS)"]
fn a_drop_ends_a_file_early_and_reopened_it_goes_on_as_it_was() {
    let host = DroppingHost::serving(clips());
    let player = player(2_000_000);
    player.set_preferred_subtitles(&[player_api::ENGLISH]);
    let request = PlaybackRequest {
        url: host.url("film.mkv"),
        subtitles: vec![srt("one.srt"), srt("two.srt")],
        ..PlaybackRequest::default()
    };
    player.play(&request).expect("accepted");
    wait_until_playing(&player, 3_000);
    player.show_subtitle_file(&srt("two.srt")).expect("shows");
    host.drop_line();
    let broke_off = wait_for_the_end(&player, Duration::from_secs(70));
    println!("broke off: {broke_off:?}");
    assert!(has_ended_early(&broke_off), "{broke_off:?}");
    player.set_paused(true).expect("paused");
    host.come_back();
    player
        .play(&once_more(&request, &broke_off))
        .expect("accepted");
    let paused = watch(&player, Duration::from_secs(2));
    assert_eq!(paused.state, Some(PlaybackState::Paused));
    assert!(
        (paused.position_ms - broke_off.position_ms).abs() < 500,
        "{paused:?}"
    );
    assert_eq!(player.shown_subtitle_file(), Some(srt("two.srt")));
    player.set_paused(false).expect("plays");
    let after = watch(&player, Duration::from_secs(5));
    assert_eq!(after.state, Some(PlaybackState::Playing));
    assert!(
        after.position_ms > broke_off.position_ms + 4_000,
        "{after:?}"
    );
}

/// The proxy waits 30 s; after that the stream ends early, without a hole. Opened again it goes on
/// there, with the sound the viewer had chosen and without a subtitle, as they had turned it off.
#[test]
#[ignore = "needs libmpv (CS_LIBMPV_PATH) and clips (CS_DROP_CLIPS)"]
fn a_drop_longer_than_the_patience_ends_an_hls_stream_early_and_reopened_it_goes_on() {
    let host = DroppingHost::serving(clips());
    let player = player(2_000_000);
    player.set_preferred_subtitles(&[player_api::ENGLISH]);
    let request = PlaybackRequest {
        url: host.url("master.m3u8"),
        kind: StreamKind::Hls,
        subtitles: vec![srt("one.srt")],
        ..PlaybackRequest::default()
    };
    player.play(&request).expect("accepted");
    wait_until_playing(&player, 3_000);
    let audio: Vec<i64> = player
        .tracks()
        .iter()
        .filter(|track| track.kind == TrackKind::Audio)
        .map(|track| track.id)
        .collect();
    let other = *audio.last().expect("sound");
    assert_ne!(selected(&player, TrackKind::Audio), Some(other));
    player
        .select_track(TrackKind::Audio, Some(other))
        .expect("switches");
    player.select_track(TrackKind::Subtitle, None).expect("off");
    host.drop_line();
    let started = Instant::now();
    let broke_off = wait_for_the_end(&player, Duration::from_secs(60));
    println!("broke off after {:?}: {broke_off:?}", started.elapsed());
    assert!(
        started.elapsed() > Duration::from_secs(25),
        "it gave up too soon"
    );
    assert!(has_ended_early(&broke_off), "{broke_off:?}");
    host.come_back();
    player
        .play(&once_more(&request, &broke_off))
        .expect("accepted");
    wait_until_playing(&player, broke_off.position_ms + 3_000);
    assert!(
        player.status().position_ms < broke_off.position_ms + 6_000,
        "a jump"
    );
    assert_eq!(selected(&player, TrackKind::Audio), Some(other));
    assert_eq!(selected(&player, TrackKind::Subtitle), None);
}

/// A file that is cut short ends at the same place again, however often it is opened.
#[test]
#[ignore = "needs libmpv (CS_LIBMPV_PATH) and clips (CS_DROP_CLIPS)"]
fn a_drop_is_not_what_ends_a_file_that_is_cut_short() {
    let host = DroppingHost::serving(clips());
    let player = player(64 << 20);
    let request = PlaybackRequest {
        url: host.url("cut_film.mkv"),
        start_position_ms: 20_000,
        ..PlaybackRequest::default()
    };
    player.play(&request).expect("accepted");
    let end = wait_for_the_end(&player, Duration::from_secs(20));
    println!("ended: {end:?}");
    assert!(has_ended_early(&end), "{end:?}");
    for _ in 0..3 {
        player.play(&once_more(&request, &end)).expect("accepted");
        let again = wait_for_the_end(&player, Duration::from_secs(5));
        println!("again: {again:?}");
        assert!(again.position_ms <= end.position_ms + 1_000, "{again:?}");
    }
}

/// One piece never comes from a host that answers everything else: the player goes on without its
/// 4 s, soon, and the film does not break off.
fn play_past_a_bad_piece(path: &str, bad: Bad) {
    let host = DroppingHost::serving(clips());
    let how = format!("{bad:?}");
    host.never_gives(bad);
    // Little is kept ahead, so a long wait for the piece is a wait for the viewer.
    let player = player(2_000_000);
    player
        .play(&PlaybackRequest {
            url: host.url(path),
            kind: StreamKind::Hls,
            ..PlaybackRequest::default()
        })
        .expect("accepted");
    wait_until_playing(&player, 1_000);
    let started = Instant::now();
    let mut waited = Duration::ZERO;
    while player.status().position_ms < 32_000 && started.elapsed() < Duration::from_secs(75) {
        std::thread::sleep(LOOK_EVERY);
        let status = player.status();
        if status.is_buffering {
            waited += LOOK_EVERY;
        }
        if status.state == PlaybackState::Ended {
            break;
        }
    }
    let end = player.status();
    println!(
        "{path} {how}: after {:?} at {} ms, {:?}, waited {waited:?}",
        started.elapsed(),
        end.position_ms,
        end.state
    );
    player.stop().expect("stops");
    assert_eq!(end.state, PlaybackState::Playing);
    assert!(end.position_ms >= 32_000, "it did not get past the piece");
}

#[test]
#[ignore = "needs libmpv (CS_LIBMPV_PATH) and clips (CS_DROP_CLIPS)"]
fn a_drop_is_not_a_piece_that_is_reset_every_time() {
    play_past_a_bad_piece("ts/index.m3u8", Bad::Reset("seg0005.ts"));
}

#[test]
#[ignore = "needs libmpv (CS_LIBMPV_PATH) and clips (CS_DROP_CLIPS)"]
fn a_drop_is_not_a_piece_that_is_reset_every_time_beside_a_separate_sound() {
    play_past_a_bad_piece("master.m3u8", Bad::Reset("ts/seg0005.ts"));
}

#[test]
#[ignore = "needs libmpv (CS_LIBMPV_PATH) and clips (CS_DROP_CLIPS)"]
fn a_drop_is_not_a_piece_that_breaks_off_every_time() {
    play_past_a_bad_piece("ts/index.m3u8", Bad::BreaksOff("seg0005.ts", 300_000));
}

#[test]
#[ignore = "needs libmpv (CS_LIBMPV_PATH) and clips (CS_DROP_CLIPS)"]
fn a_drop_is_not_a_piece_the_host_stays_silent_about() {
    play_past_a_bad_piece("ts/index.m3u8", Bad::Silent("seg0005.ts"));
}
