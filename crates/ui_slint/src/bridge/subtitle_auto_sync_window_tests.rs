use std::path::PathBuf;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use core_model::SubtitleTrack;
use player_api::{
    MediaTrack, PlaybackRequest, PlaybackStatus, PlayerError, SoundCopy, SubtitleDelay,
    SubtitleSource, TimeRange, TrackKind, VideoPlayer,
};
use slint::Model;
use subtitle_sync::{made_up_speech, Span};

use super::*;
use crate::bridge::event_dispatch::drain_events;
use crate::bridge::player_exit::exit_player;
use crate::bridge::player_polling::poll_player;
use crate::bridge::test_bridge::TestBridge;
use crate::seek_bar::format_time;

/// The player holds the first four minutes of the film, unless a test says otherwise.
const HELD_MS: i64 = 240_000;

struct State {
    is_paused: bool,
    delay_ms: i64,
}

/// Plays a film in which people speak, with a subtitle file showing.
struct SpeakingPlayer {
    state: Mutex<State>,
    file: String,
    film: Vec<Span>,
    held_ms: AtomicI64,
    /// How long copying the sound takes: until this many looks at `keep_going` said yes.
    patience: AtomicI64,
}

impl SpeakingPlayer {
    fn state(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl VideoPlayer for SpeakingPlayer {
    fn play(&self, _: &PlaybackRequest) -> Result<(), PlayerError> {
        Ok(())
    }
    fn set_paused(&self, paused: bool) -> Result<(), PlayerError> {
        self.state().is_paused = paused;
        Ok(())
    }
    fn seek_to(&self, _: i64) -> Result<(), PlayerError> {
        Ok(())
    }
    fn stop(&self) -> Result<(), PlayerError> {
        Ok(())
    }
    fn status(&self) -> PlaybackStatus {
        PlaybackStatus {
            state: if self.state().is_paused {
                PlaybackState::Paused
            } else {
                PlaybackState::Playing
            },
            position_ms: 1_000,
            duration_ms: 600_000,
            has_video: true,
            downloaded: vec![TimeRange {
                start_ms: 0,
                end_ms: self.held_ms.load(Ordering::SeqCst),
            }],
            ..PlaybackStatus::default()
        }
    }
    fn tracks(&self) -> Vec<MediaTrack> {
        vec![MediaTrack {
            id: 1,
            kind: TrackKind::Subtitle,
            language: String::new(),
            title: "Arabic".to_owned(),
            selected: true,
            external: true,
        }]
    }
    fn set_subtitle_delay(&self, delay: SubtitleDelay) -> Result<(), PlayerError> {
        self.state().delay_ms = delay.ms();
        Ok(())
    }
    fn shown_subtitle_file(&self) -> Option<SubtitleSource> {
        Some(SubtitleSource {
            url: self.file.clone(),
            language: "Arabic".to_owned(),
        })
    }
    fn copy_sound(
        &self,
        _: i64,
        _: i64,
        keep_going: &dyn Fn() -> bool,
    ) -> Result<SoundCopy, PlayerError> {
        while self.patience.fetch_sub(1, Ordering::SeqCst) > 0 {
            if !keep_going() {
                return Err(PlayerError::Unavailable("stopped".to_owned()));
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        Ok(SoundCopy {
            start_ms: 0,
            samples: made_up_speech(&self.film, 0, self.held_ms.load(Ordering::SeqCst)),
        })
    }
}

/// Ten minutes of dialogue without a rhythm.
fn dialogue(mut seed: i64) -> Vec<Span> {
    let mut roll = |from: i64, to: i64| {
        seed = (seed * 1_103_515_245 + 12_345) % 2_147_483_648;
        from + (seed >> 8) % (to - from)
    };
    let (mut lines, mut at) = (Vec::new(), 1_000);
    while at < 600_000 {
        let end = at + roll(800, 3_500);
        lines.push(Span {
            start_ms: at,
            end_ms: end,
        });
        at = end + roll(200, 4_000);
    }
    lines
}

fn srt(lines: &[Span], late_ms: i64) -> String {
    let time = |ms: i64| {
        format!(
            "00:{:02}:{:02},{:03}",
            ms / 60_000,
            ms / 1000 % 60,
            ms % 1000
        )
    };
    let cue = |line: &Span| {
        let (start, end) = (line.start_ms + late_ms, line.end_ms + late_ms);
        format!("{} --> {}\nأين كنت؟\n\n", time(start), time(end))
    };
    lines.iter().map(cue).collect()
}

struct Rig {
    bridge: TestBridge,
    player: Arc<SpeakingPlayer>,
    file: PathBuf,
}

impl Rig {
    /// The player open with the subtitle of `said`, shown `late_ms` too late.
    fn new(label: &str, said: &[Span], late_ms: i64) -> Self {
        let file = std::env::temp_dir().join(format!("cs_{label}_{}.srt", std::process::id()));
        std::fs::write(&file, srt(said, late_ms)).expect("srt written");
        let url = file.to_string_lossy().into_owned();
        let player = Arc::new(SpeakingPlayer {
            state: Mutex::new(State {
                is_paused: false,
                delay_ms: 0,
            }),
            file: url.clone(),
            film: dialogue(1),
            held_ms: AtomicI64::new(HELD_MS),
            patience: AtomicI64::new(0),
        });
        let bridge = TestBridge::with_player(label, Arc::clone(&player) as Arc<dyn VideoPlayer>);
        crate::bridge::subtitle_timing::wire_subtitle_timing(&bridge.ctx, &bridge.ui);
        bridge.ctx.session.borrow_mut().ready_subtitles = vec![SubtitleTrack {
            lang: "Arabic".to_owned(),
            url,
            ..SubtitleTrack::default()
        }];
        bridge.ui.set_player_open(true);
        poll_player(&bridge.ctx, &bridge.ui);
        Self {
            bridge,
            player,
            file,
        }
    }

    /// The same, with a sync that listens until it is stopped.
    fn listening(label: &str) -> Self {
        let rig = Self::new(label, &dialogue(1), 2_000);
        rig.player.patience.store(i64::MAX, Ordering::SeqCst);
        rig.timing().invoke_sync();
        rig
    }

    /// The same, once the first minutes were not enough.
    fn listening_while_watching(label: &str) -> Self {
        let rig = Self::listening(label);
        show_stage(&rig.bridge.ctx, SyncStage::WhileWatching);
        assert!(!rig.timing().get_syncing());
        assert!(rig.timing().get_sync_goes_on());
        rig
    }

    /// Lets the sync come to its answer.
    fn answer(&self) {
        self.player.patience.store(0, Ordering::SeqCst);
        let deadline = Instant::now() + Duration::from_secs(20);
        while self.timing().get_sync_goes_on() || self.timing().get_syncing() {
            assert!(Instant::now() < deadline, "the sync never ended");
            self.settle();
        }
    }

    fn timing(&self) -> SubtitleTiming<'_> {
        self.bridge.ui.global::<SubtitleTiming>()
    }

    fn sync_to_the_end(&self) {
        self.timing().invoke_sync();
        let deadline = Instant::now() + Duration::from_secs(20);
        while self.timing().get_syncing() {
            assert!(Instant::now() < deadline, "the sync never ended");
            std::thread::sleep(Duration::from_millis(5));
            drain_events(&self.bridge.ctx, &self.bridge.ui);
        }
    }

    /// Lets whatever still comes in arrive.
    fn settle(&self) {
        for _ in 0..40 {
            std::thread::sleep(Duration::from_millis(5));
            drain_events(&self.bridge.ctx, &self.bridge.ui);
        }
    }

    fn text(&self) -> String {
        self.timing().get_sync_text().into()
    }
}

impl Drop for Rig {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.file);
    }
}

#[test]
fn the_video_stops_the_subtitles_are_moved_and_it_goes_on() {
    let rig = Rig::new("sync_moves", &dialogue(1), 2_000);
    assert!(rig.timing().get_can_sync());
    rig.player.patience.store(20, Ordering::SeqCst);
    rig.timing().invoke_sync();
    assert!(rig.player.state().is_paused, "stopped while it listens");
    assert!(rig.timing().get_syncing());
    assert_eq!(rig.text(), "Listening to the film…");
    rig.sync_to_the_end();
    let moved = rig.player.state().delay_ms;
    assert!((moved + 2_000).abs() <= 150, "{moved}");
    assert!(!rig.player.state().is_paused, "and it goes on");
    assert_eq!(rig.text(), "Moved to where people speak.");
    assert!(rig.timing().get_sentence().ends_with("earlier"));
    assert_eq!(rig.timing().get_ms_text(), moved.to_string().as_str());
}

/// The file belongs to a film that ran faster; typing a delay or matching a line keeps the speed the
/// sync found, and Reset does not.
#[test]
fn a_delay_typed_or_matched_afterwards_keeps_the_speed_the_sync_found() {
    let speed = 25.0 / 24.0;
    let faster = |ms: i64| (ms as f64 / speed) as i64;
    let said: Vec<Span> = dialogue(1)
        .iter()
        .map(|line| Span {
            start_ms: faster(line.start_ms),
            end_ms: faster(line.end_ms),
        })
        .collect();
    let rig = Rig::new("sync_speed", &said, 0);
    rig.player.held_ms.store(590_000, Ordering::SeqCst);
    rig.sync_to_the_end();
    let playback = rig.bridge.ctx.services.playback.as_ref().expect("a player");
    let found = playback.subtitle_delay();
    assert!((found.speed() - speed).abs() < 1e-6, "{found:?}");
    assert!(rig.timing().get_sentence().ends_with("this film's speed"));

    assert!(rig.timing().invoke_typed("-300".into()));
    assert_eq!(playback.subtitle_delay(), found.with_ms(-300));
    rig.timing().invoke_match_line();
    let deadline = Instant::now() + Duration::from_secs(10);
    while rig.timing().get_lines().row_count() == 0 {
        assert!(Instant::now() < deadline, "the lines never came");
        rig.settle();
    }
    let last = rig.timing().get_lines().iter().last().expect("lines");
    let start_ms = said.last().expect("lines").start_ms;
    let shown_ms = found.with_ms(-300).shown_at(start_ms);
    assert_eq!(last.time, format_time(shown_ms).as_str());
    rig.timing().invoke_choose_line(0);
    assert_eq!(playback.subtitle_delay().speed(), found.speed());
    rig.timing().invoke_reset();
    assert_eq!(playback.subtitle_delay(), SubtitleDelay::NONE);
}

#[test]
fn a_file_of_another_film_is_left_alone_and_the_panel_says_why() {
    let rig = Rig::new("sync_other", &dialogue(77), 0);
    rig.player.state().is_paused = true;
    rig.timing().invoke_move(300);
    rig.sync_to_the_end();
    assert_eq!(rig.player.state().delay_ms, 300);
    assert!(rig.timing().get_sync_refused());
    assert!(
        rig.text().starts_with("Nothing changed: "),
        "{}",
        rig.text()
    );
    assert!(rig.player.state().is_paused, "it was paused before");
    rig.timing().invoke_move(100);
    assert_eq!(rig.text(), "", "a step by hand ends the matter");
}

#[test]
fn cancel_leaves_everything_as_it_was_and_the_video_goes_on() {
    let rig = Rig::listening("sync_cancel");
    assert!(!rig.timing().invoke_key("x".into(), false, false));
    rig.timing().invoke_cancel_sync();
    assert!(!rig.timing().get_syncing(), "at once");
    assert!(!rig.player.state().is_paused);
    rig.settle();
    assert_eq!(rig.player.state().delay_ms, 0);
    assert_eq!(rig.text(), "");
}

#[test]
fn the_video_goes_on_while_it_still_listens_and_the_answer_comes_over_it() {
    let rig = Rig::listening_while_watching("sync_goes_on");
    assert!(!rig.player.state().is_paused, "it ran before");
    assert_eq!(
        rig.text(),
        "No sure match yet. It goes on listening while you watch."
    );
    rig.timing().invoke_sync();
    assert!(!rig.player.state().is_paused, "it is under way already");
    rig.player.state().is_paused = true;
    rig.answer();
    let moved = rig.player.state().delay_ms;
    assert!((moved + 2_000).abs() <= 150, "{moved}");
    assert!(rig.player.state().is_paused, "the viewer stopped it");
    let popup = rig.bridge.ui.get_player_feedback();
    assert_eq!(popup.as_str(), "Subtitles synced");
}

#[test]
fn moving_the_subtitles_by_hand_ends_a_sync_that_goes_on() {
    let rig = Rig::listening_while_watching("sync_by_hand");
    assert!(rig.timing().invoke_key("x".into(), false, false));
    assert!(!rig.timing().get_sync_goes_on(), "at once");
    assert!(!rig.player.state().is_paused);
    rig.player.patience.store(0, Ordering::SeqCst);
    rig.settle();
    assert_eq!(rig.player.state().delay_ms, 100, "theirs stays");
}

#[test]
fn a_sync_that_goes_on_can_be_stopped() {
    let rig = Rig::listening_while_watching("sync_stopped");
    rig.timing().invoke_cancel_sync();
    assert!(!rig.timing().get_sync_goes_on(), "at once");
    rig.player.patience.store(0, Ordering::SeqCst);
    rig.settle();
    assert_eq!(rig.player.state().delay_ms, 0);
    assert_eq!(rig.text(), "");
}

#[test]
fn a_second_press_while_it_listens_does_nothing() {
    let rig = Rig::listening("sync_twice");
    rig.timing().invoke_sync();
    assert!(rig.timing().get_syncing());
    rig.timing().invoke_cancel_sync();
    assert!(
        !rig.player.state().is_paused,
        "it knows the video ran before"
    );
}

#[test]
fn closing_the_player_ends_the_sync_and_its_answer_is_dropped() {
    let rig = Rig::listening("sync_close");
    exit_player(&rig.bridge.ctx, &rig.bridge.ui, None);
    rig.settle();
    let session = rig.bridge.ctx.session.borrow();
    assert!(session.auto_sync.running.is_none());
    assert!(session.auto_sync.note.is_none());
    assert_eq!(rig.player.state().delay_ms, 0);
}

#[test]
fn a_subtitle_inside_the_video_says_why_it_cannot_be_synced() {
    let rig = Rig::new("sync_inside", &dialogue(1), 0);
    rig.bridge.ctx.session.borrow_mut().ready_subtitles.clear();
    poll_player(&rig.bridge.ctx, &rig.bridge.ui);
    assert!(!rig.timing().get_can_sync());
    assert_eq!(rig.text(), INSIDE_VIDEO_TEXT);
    rig.timing().invoke_sync();
    assert!(!rig.timing().get_syncing());
    assert!(!rig.player.state().is_paused);
}
