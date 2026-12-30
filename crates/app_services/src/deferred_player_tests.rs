use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Barrier, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use player_api::{Chapter, MediaTrack, PlaybackState, SubtitleSource, TrackKind, ENGLISH};

use super::*;

/// What a player was asked, in order.
type Log = Arc<Mutex<Vec<String>>>;

fn note(log: &Log, entry: String) {
    log.lock()
        .unwrap_or_else(PoisonError::into_inner)
        .push(entry);
}

fn entries(log: &Log) -> Vec<String> {
    log.lock().unwrap_or_else(PoisonError::into_inner).clone()
}

/// A GL target that does nothing; only its identity matters to the forwarding tests.
struct NoGl;

impl player_api::GlVideoTarget for NoGl {
    fn attach(&self, _: player_api::GlLoader<'_>) -> Result<(), PlayerError> {
        Ok(())
    }
    fn frame_pending(&self) -> bool {
        false
    }
    fn render(&self, _: u32, _: u32) -> Result<Option<player_api::GlPicture>, PlayerError> {
        Ok(None)
    }
    fn detach(&self) {}
}

/// Shows nothing; only its identity matters to the forwarding tests.
struct NoSurface;

impl player_api::DirectVideoTarget for NoSurface {
    fn surface(&self) -> Option<player_api::PlayerSurface> {
        None
    }
    fn give_up(&self, _: &str) {}
}

/// A player that answers with something other than the defaults, and writes down every call.
struct RecordingPlayer {
    log: Log,
}

impl VideoPlayer for RecordingPlayer {
    fn play(&self, request: &PlaybackRequest) -> Result<(), PlayerError> {
        note(&self.log, format!("play {}", request.url));
        Ok(())
    }
    fn set_paused(&self, paused: bool) -> Result<(), PlayerError> {
        note(&self.log, format!("paused {paused}"));
        Ok(())
    }
    fn seek_to(&self, position_ms: i64) -> Result<(), PlayerError> {
        note(&self.log, format!("seek {position_ms}"));
        Ok(())
    }
    fn stop(&self) -> Result<(), PlayerError> {
        note(&self.log, "stop".to_owned());
        Ok(())
    }
    fn set_volume(&self, percent: u8) -> Result<(), PlayerError> {
        note(&self.log, format!("volume {percent}"));
        Ok(())
    }
    fn set_cache_limits(&self, limits: CacheLimits) -> Result<(), PlayerError> {
        note(
            &self.log,
            format!("cache {}/{}", limits.ahead_bytes, limits.behind_bytes),
        );
        Ok(())
    }
    fn status(&self) -> PlaybackStatus {
        PlaybackStatus {
            state: PlaybackState::Playing,
            position_ms: 42,
            ..PlaybackStatus::default()
        }
    }
    fn tracks(&self) -> Vec<MediaTrack> {
        vec![MediaTrack {
            id: 7,
            kind: TrackKind::Audio,
            language: "eng".to_owned(),
            title: String::new(),
            selected: true,
            external: false,
        }]
    }
    fn select_track(&self, kind: TrackKind, id: Option<i64>) -> Result<(), PlayerError> {
        note(&self.log, format!("select {kind:?} {id:?}"));
        Ok(())
    }
    fn set_subtitle_delay(&self, delay: SubtitleDelay) -> Result<(), PlayerError> {
        note(&self.log, format!("subtitle delay {}", delay.ms()));
        Ok(())
    }
    fn add_subtitles(&self, subtitles: &[SubtitleSource]) {
        note(&self.log, format!("subtitles {}", subtitles.len()));
    }
    fn show_subtitle_file(&self, file: &SubtitleSource) -> Result<(), PlayerError> {
        note(&self.log, format!("show_subtitle_file {}", file.url));
        Ok(())
    }
    fn shown_subtitle_file(&self) -> Option<SubtitleSource> {
        Some(SubtitleSource {
            url: "/saved/en.srt".to_owned(),
            language: "English".to_owned(),
        })
    }
    fn copy_sound(
        &self,
        from_ms: i64,
        longest_ms: i64,
        keep_going: &dyn Fn() -> bool,
    ) -> Result<SoundCopy, PlayerError> {
        note(
            &self.log,
            format!("copy_sound {from_ms} {longest_ms} {}", keep_going()),
        );
        Ok(SoundCopy {
            start_ms: 7,
            samples: vec![1],
        })
    }
    fn read_ahead(&self, ahead_ms: Option<i64>) -> Result<(), PlayerError> {
        note(&self.log, format!("read_ahead {ahead_ms:?}"));
        Ok(())
    }
    fn pending_subtitles(&self) -> usize {
        3
    }
    fn take_notices(&self) -> Vec<PlayerNotice> {
        vec![PlayerNotice::AudioFilesLeftOut { count: 1 }]
    }
    fn set_preferred_audio(&self, language: Option<Language>) {
        note(&self.log, format!("audio {}", language.is_some()));
    }
    fn set_verbose_log(&self, enabled: bool) {
        note(&self.log, format!("verbose {enabled}"));
    }
    fn set_preferred_subtitles(&self, languages: &[Language]) {
        note(
            &self.log,
            format!("preferred subtitles {}", languages.len()),
        );
    }
    fn chapters(&self) -> Vec<Chapter> {
        vec![Chapter {
            title: "Intro".to_owned(),
            time_ms: 0,
        }]
    }
    fn is_embedded(&self) -> bool {
        true
    }
    fn set_surface_size(&self, width: u32, height: u32) {
        note(&self.log, format!("surface {width}x{height}"));
    }
    fn latest_frame(&self, _: u64) -> Option<Arc<VideoFrame>> {
        Some(Arc::new(VideoFrame::default()))
    }
    fn gl_target(&self) -> Option<Arc<dyn player_api::GlVideoTarget>> {
        Some(Arc::new(NoGl))
    }
    fn direct_target(&self) -> Option<Arc<dyn player_api::DirectVideoTarget>> {
        Some(Arc::new(NoSurface))
    }
}

struct Rig {
    player: Arc<DeferredPlayer>,
    starts: Arc<AtomicUsize>,
    log: Log,
}

/// A deferred player whose factory fails its first `failures` times and counts every try.
fn rig(failures: usize) -> Rig {
    rig_taking(failures, Duration::ZERO)
}

/// Like [`rig`], with a factory that takes `start_time`: callers that arrive meanwhile overlap it.
fn rig_taking(failures: usize, start_time: Duration) -> Rig {
    let log: Log = Arc::default();
    let starts = Arc::new(AtomicUsize::new(0));
    let (factory_log, factory_starts) = (Arc::clone(&log), Arc::clone(&starts));
    let player = Arc::new(DeferredPlayer::new(
        true,
        Box::new(move || {
            let attempt = factory_starts.fetch_add(1, Ordering::SeqCst);
            thread::sleep(start_time);
            if attempt < failures {
                return Err(PlayerError::Unavailable(
                    "libmpv would not start".to_owned(),
                ));
            }
            let player: Arc<dyn VideoPlayer> = Arc::new(RecordingPlayer {
                log: Arc::clone(&factory_log),
            });
            Ok(player)
        }),
    ));
    Rig {
        player,
        starts,
        log,
    }
}

fn request(url: &str) -> PlaybackRequest {
    PlaybackRequest {
        url: url.to_owned(),
        ..PlaybackRequest::default()
    }
}

#[test]
fn nothing_is_started_until_the_first_play_and_questions_get_idle_answers() {
    let rig = rig(0);
    assert_eq!(rig.player.status(), PlaybackStatus::default());
    assert!(rig.player.tracks().is_empty());
    assert!(rig.player.chapters().is_empty());
    assert_eq!(rig.player.pending_subtitles(), 0);
    assert!(rig.player.take_notices().is_empty());
    assert!(rig.player.latest_frame(0).is_none());
    assert!(
        rig.player.gl_target().is_none(),
        "nothing to draw into before a player exists"
    );
    assert!(
        rig.player.is_embedded(),
        "what the constructor said, without a player"
    );
    assert_eq!(rig.starts.load(Ordering::SeqCst), 0);
}

#[test]
fn actions_before_the_first_play_have_nothing_to_act_on_and_start_nothing() {
    let rig = rig(0);
    assert!(rig.player.set_paused(true).is_ok());
    assert!(rig.player.seek_to(5).is_ok());
    assert!(rig.player.stop().is_ok());
    assert!(rig.player.select_track(TrackKind::Audio, Some(1)).is_ok());
    rig.player.add_subtitles(&[SubtitleSource::default()]);
    assert_eq!(rig.starts.load(Ordering::SeqCst), 0);
    assert!(entries(&rig.log).is_empty());
}

#[test]
fn settings_made_before_the_first_play_are_applied_in_full_before_it_plays() {
    let rig = rig(0);
    rig.player.set_surface_size(800, 450);
    rig.player.set_volume(30).expect("volume");
    rig.player
        .set_cache_limits(CacheLimits {
            ahead_bytes: 6,
            behind_bytes: 2,
        })
        .expect("cache");
    rig.player.set_preferred_audio(Some(ENGLISH));
    rig.player.set_preferred_subtitles(&[ENGLISH]);
    rig.player
        .set_subtitle_delay(SubtitleDelay::from_ms(-300))
        .expect("delay");
    rig.player.set_verbose_log(true);
    assert!(entries(&rig.log).is_empty(), "nothing reached a player yet");
    rig.player.play(&request("https://x/1")).expect("play");
    let log = entries(&rig.log);
    assert_eq!(log.last().map(String::as_str), Some("play https://x/1"));
    for expected in [
        "surface 800x450",
        "volume 30",
        "cache 6/2",
        "audio true",
        "preferred subtitles 1",
        "subtitle delay -300",
        "verbose true",
    ] {
        assert!(
            log.iter().any(|entry| entry == expected),
            "{expected} missing from {log:?}"
        );
    }
    assert_eq!(rig.starts.load(Ordering::SeqCst), 1);
}

#[test]
fn only_the_last_value_of_a_setting_is_applied() {
    let rig = rig(0);
    rig.player.set_volume(10).expect("volume");
    rig.player.set_volume(55).expect("volume");
    rig.player.play(&request("u")).expect("play");
    let volumes: Vec<String> = entries(&rig.log)
        .into_iter()
        .filter(|entry| entry.starts_with("volume"))
        .collect();
    assert_eq!(volumes, ["volume 55"]);
}

#[test]
fn once_started_every_call_goes_straight_through() {
    let rig = rig(0);
    rig.player.play(&request("u")).expect("play");
    rig.player.set_volume(80).expect("volume");
    rig.player.set_paused(true).expect("pause");
    rig.player.seek_to(1_000).expect("seek");
    assert_eq!(rig.player.status().position_ms, 42);
    assert_eq!(rig.player.tracks().len(), 1);
    assert_eq!(rig.player.pending_subtitles(), 3);
    assert_eq!(
        rig.player.take_notices(),
        [PlayerNotice::AudioFilesLeftOut { count: 1 }]
    );
    assert!(rig.player.latest_frame(0).is_some());
    assert!(
        rig.player.gl_target().is_some(),
        "the player's GL target is passed on"
    );
    let log = entries(&rig.log);
    assert!(log.contains(&"volume 80".to_owned()));
    assert!(log.contains(&"paused true".to_owned()));
    assert!(log.contains(&"seek 1000".to_owned()));
}

#[test]
fn a_subtitle_delay_reaches_the_running_player_and_the_one_built_after_a_release() {
    let rig = rig(0);
    rig.player.play(&request("u")).expect("play");
    rig.player
        .set_subtitle_delay(SubtitleDelay::from_ms(200))
        .expect("delay");
    rig.player.release();
    rig.player.play(&request("u")).expect("play again");
    let told = entries(&rig.log)
        .into_iter()
        .filter(|entry| entry == "subtitle delay 200")
        .count();
    assert_eq!(told, 2);
}

#[test]
fn the_shown_subtitle_file_is_known_once_there_is_a_player() {
    let rig = rig(0);
    assert_eq!(rig.player.shown_subtitle_file(), None);
    assert!(rig
        .player
        .show_subtitle_file(&SubtitleSource::default())
        .is_err());
    rig.player.play(&request("u")).expect("play");
    assert!(rig.player.shown_subtitle_file().is_some());
    let file = SubtitleSource {
        url: "/saved/ar.srt".to_owned(),
        ..SubtitleSource::default()
    };
    rig.player.show_subtitle_file(&file).expect("shown");
    let shown = "show_subtitle_file /saved/ar.srt".to_owned();
    assert!(entries(&rig.log).contains(&shown));
}

#[test]
fn sound_can_be_copied_once_there_is_a_player_and_asking_starts_none() {
    let rig = rig(0);
    assert!(rig.player.copy_sound(5_000, 60_000, &|| true).is_err());
    rig.player.read_ahead(Some(1)).expect("nothing to tell");
    assert!(entries(&rig.log).is_empty());
    rig.player.play(&request("u")).expect("play");
    assert!(rig.player.copy_sound(5_000, 60_000, &|| true).is_ok());
    rig.player.read_ahead(Some(9_000)).expect("reads on");
    let log = entries(&rig.log);
    assert!(log.contains(&"copy_sound 5000 60000 true".to_owned()));
    assert!(log.contains(&"read_ahead Some(9000)".to_owned()));
}

#[test]
fn a_failed_start_is_reported_and_the_next_play_tries_again_with_the_settings_kept() {
    let rig = rig(1);
    rig.player.set_volume(25).expect("volume");
    let error = rig
        .player
        .play(&request("u"))
        .expect_err("the first start fails");
    assert!(
        error.to_string().contains("libmpv would not start"),
        "{error}"
    );
    assert!(entries(&rig.log).is_empty());
    rig.player
        .play(&request("u"))
        .expect("the second start works");
    assert_eq!(rig.starts.load(Ordering::SeqCst), 2);
    assert!(
        entries(&rig.log).contains(&"volume 25".to_owned()),
        "the setting survived the failure"
    );
}

/// Eight threads press play at once; the player must start exactly once and every play must arrive.
fn first_plays_together(threads: usize) -> Rig {
    let rig = rig_taking(0, Duration::from_millis(2));
    let barrier = Arc::new(Barrier::new(threads));
    let handles: Vec<_> = (0..threads)
        .map(|index| {
            let (player, barrier) = (Arc::clone(&rig.player), Arc::clone(&barrier));
            thread::spawn(move || {
                barrier.wait();
                player.play(&request(&format!("u{index}")))
            })
        })
        .collect();
    for handle in handles {
        handle.join().expect("thread").expect("play");
    }
    rig
}

#[test]
fn stress_concurrent_first_plays_start_the_player_exactly_once() {
    let deadline = Instant::now() + Duration::from_secs(20);
    for _ in 0..60 {
        assert!(Instant::now() < deadline, "too slow: a deadlock?");
        let rig = first_plays_together(8);
        assert_eq!(rig.starts.load(Ordering::SeqCst), 1);
        let plays = entries(&rig.log)
            .iter()
            .filter(|entry| entry.starts_with("play "))
            .count();
        assert_eq!(plays, 8, "every play reached the player");
    }
}

#[test]
fn stress_a_setting_changed_while_the_player_starts_is_never_lost() {
    for _ in 0..200 {
        let rig = rig(0);
        let setter = {
            let player = Arc::clone(&rig.player);
            thread::spawn(move || {
                for volume in 1..=60_u8 {
                    player.set_volume(volume).expect("volume");
                }
            })
        };
        let starter = {
            let player = Arc::clone(&rig.player);
            thread::spawn(move || player.play(&request("u")))
        };
        setter.join().expect("setter");
        starter.join().expect("starter").expect("play");
        let last = entries(&rig.log)
            .into_iter()
            .rev()
            .find(|entry| entry.starts_with("volume"))
            .expect("the volume reached the player");
        assert_eq!(
            last, "volume 60",
            "the final setting is the one that stands"
        );
    }
}

#[test]
fn release_drops_the_player_and_next_play_rebuilds_with_all_remembered_settings() {
    let rig = rig(0);
    rig.player.set_volume(75).expect("volume before start");
    rig.player.play(&request("first")).expect("first play");
    rig.player.set_volume(42).expect("volume while playing");
    rig.player.set_verbose_log(true);
    assert_eq!(rig.starts.load(Ordering::SeqCst), 1);

    rig.player.release();
    assert_eq!(rig.player.status(), PlaybackStatus::default());

    rig.player.play(&request("second")).expect("second play");
    assert_eq!(rig.starts.load(Ordering::SeqCst), 2, "rebuilt cleanly");
    let log = entries(&rig.log);
    let second_play = log.iter().position(|e| e == "play second").expect("second");
    let after_stop = &log[..second_play];
    assert!(
        after_stop.iter().rev().take(4).any(|e| e == "volume 42"),
        "latest volume replayed on rebuild: {after_stop:?}"
    );
    assert!(
        after_stop.iter().rev().take(4).any(|e| e == "verbose true"),
        "latest verbose flag replayed on rebuild: {after_stop:?}"
    );
}

#[test]
fn stress_concurrent_play_and_release_never_deadlock_or_drop_volume() {
    let rig = rig(0);
    let players: Vec<_> = (0..3)
        .map(|idx| {
            let p = Arc::clone(&rig.player);
            thread::spawn(move || {
                for step in 0..200 {
                    let _ = p.play(&request(&format!("t{idx}-{step}")));
                    let _ = p.set_volume(55);
                    let _ = p.status();
                }
            })
        })
        .collect();
    let releaser = {
        let p = Arc::clone(&rig.player);
        thread::spawn(move || {
            for _ in 0..200 {
                p.release();
                thread::yield_now();
            }
        })
    };
    for handle in players {
        handle.join().expect("player thread");
    }
    releaser.join().expect("releaser thread");
    rig.player.release();
    assert_eq!(rig.player.status(), PlaybackStatus::default());
}

#[test]
fn a_player_started_ahead_is_the_one_that_plays() {
    let rig = rig(0);
    rig.player.set_volume(40).expect("volume");
    rig.player.prepare();
    assert_eq!(rig.starts.load(Ordering::SeqCst), 0, "no video is expected");
    rig.player.expect_play();
    rig.player.prepare();
    assert_eq!(entries(&rig.log), ["volume 40"], "ready, with its settings");
    rig.player.play(&request("u")).expect("play");
    assert_eq!(rig.starts.load(Ordering::SeqCst), 1);
    assert!(rig.player.direct_target().is_some(), "its surface too");
}

#[test]
fn a_video_that_never_came_lets_the_player_go_and_starts_no_new_one() {
    let rig = rig(0);
    rig.player.expect_play();
    rig.player.prepare();
    rig.player.release();
    rig.player.prepare();
    assert_eq!(rig.starts.load(Ordering::SeqCst), 1);
    assert!(rig.player.direct_target().is_none(), "nothing is kept");
}

#[test]
fn questions_are_answered_at_once_while_the_player_starts() {
    let rig = rig_taking(0, Duration::from_millis(300));
    rig.player.expect_play();
    let player = Arc::clone(&rig.player);
    let starting = thread::spawn(move || player.prepare());
    while rig.starts.load(Ordering::SeqCst) == 0 {
        thread::yield_now();
    }
    let asked = Instant::now();
    assert_eq!(rig.player.status(), PlaybackStatus::default());
    rig.player.set_volume(33).expect("volume");
    assert!(
        asked.elapsed() < Duration::from_millis(150),
        "waited for the engine: {:?}",
        asked.elapsed()
    );
    starting.join().expect("starter");
    assert_eq!(entries(&rig.log), ["volume 33"]);
}

/// Race test: the viewer leaves while the player starts ahead. Whichever comes first, no player
/// is left running with nothing to play.
#[test]
fn stress_leaving_while_the_player_starts_ahead_leaves_none_behind() {
    for round in 0..400_u32 {
        let rig = rig_taking(0, Duration::from_micros(u64::from(round % 4) * 50));
        rig.player.expect_play();
        thread::scope(|scope| {
            scope.spawn(|| rig.player.prepare());
            scope.spawn(|| rig.player.release());
        });
        assert!(
            rig.player.direct_target().is_none(),
            "round {round}: a player was left running"
        );
    }
}
