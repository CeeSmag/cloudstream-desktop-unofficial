//! T4: the connection drops while the real libmpv plays, and comes back.
//!
//! Needs libmpv and a folder of clips of a few minutes: `ts/index.m3u8` and `fmp4/index.m3u8`
//! (complete playlists with pieces of 4 s) and `film.mkv`:
//! `CS_LIBMPV_PATH=...\libmpv-2.dll CS_DROP_CLIPS=...\clips cargo test -p app_shell --lib -- --ignored drop --nocapture`

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use app_services::RoutedPlayer;
use player_api::{CacheLimits, PlaybackRequest, PlaybackState, StreamKind, VideoPlayer};
use player_mpv::{locate_libmpv, MpvPlayer, PlayerOptions};

use crate::dropping_host::DroppingHost;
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
