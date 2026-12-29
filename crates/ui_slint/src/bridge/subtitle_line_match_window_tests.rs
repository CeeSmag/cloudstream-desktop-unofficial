use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use core_model::SubtitleTrack;
use player_api::{
    MediaTrack, PlaybackRequest, PlaybackStatus, PlayerError, SubtitleSource, TrackKind,
    VideoPlayer,
};

use super::*;
use crate::bridge::event_dispatch::drain_events;
use crate::bridge::player_exit::exit_player;
use crate::bridge::player_polling::poll_player;
use crate::bridge::test_bridge::TestBridge;

const POSITION_MS: i64 = 65_000;

struct State {
    is_paused: bool,
    delay_ms: i64,
}

/// Plays at one place, with a subtitle file showing.
struct FilePlayer {
    state: Mutex<State>,
    file: String,
}

impl FilePlayer {
    fn state(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl VideoPlayer for FilePlayer {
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
            position_ms: POSITION_MS,
            duration_ms: 600_000,
            has_video: true,
            ..PlaybackStatus::default()
        }
    }
    fn tracks(&self) -> Vec<MediaTrack> {
        vec![MediaTrack {
            id: 1,
            kind: TrackKind::Subtitle,
            language: String::new(),
            title: "English".to_owned(),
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
            language: "English".to_owned(),
        })
    }
}

struct Rig {
    bridge: TestBridge,
    player: Arc<FilePlayer>,
    file: PathBuf,
}

impl Rig {
    /// The player open at [`POSITION_MS`] with `text` as the subtitle file that shows.
    fn new(label: &str, text: &str) -> Self {
        let file = std::env::temp_dir().join(format!("cs_{label}_{}.srt", std::process::id()));
        std::fs::write(&file, text).expect("srt written");
        let url = file.to_string_lossy().into_owned();
        let player = Arc::new(FilePlayer {
            state: Mutex::new(State {
                is_paused: false,
                delay_ms: 0,
            }),
            file: url.clone(),
        });
        let bridge = TestBridge::with_player(label, Arc::clone(&player) as Arc<dyn VideoPlayer>);
        crate::bridge::subtitle_timing::wire_subtitle_timing(&bridge.ctx, &bridge.ui);
        bridge.ctx.session.borrow_mut().ready_subtitles = vec![SubtitleTrack {
            lang: "English".to_owned(),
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

    fn timing(&self) -> SubtitleTiming<'_> {
        self.bridge.ui.global::<SubtitleTiming>()
    }

    /// Presses the button and waits until the file was read.
    fn match_line(&self) {
        self.timing().invoke_match_line();
        self.wait_for_answer(|| !self.is_reading());
    }

    /// The lines on screen, as "time text".
    fn listed(&self) -> Vec<String> {
        let lines = self.timing().get_lines();
        lines
            .iter()
            .map(|line| format!("{} {}", line.time, line.text))
            .collect()
    }

    fn is_reading(&self) -> bool {
        let session = self.bridge.ctx.session.borrow();
        let choosing = session.line_match.as_ref();
        choosing.is_some_and(|choosing| choosing.lines.is_empty())
    }

    fn wait_for_answer(&self, is_done: impl Fn() -> bool) {
        let deadline = Instant::now() + Duration::from_secs(10);
        while !is_done() {
            assert!(Instant::now() < deadline, "the lines never came");
            std::thread::sleep(Duration::from_millis(5));
            drain_events(&self.bridge.ctx, &self.bridge.ui);
        }
    }
}

impl Drop for Rig {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.file);
    }
}

const THREE_LINES: &str = "1\n00:01:00,000 --> 00:01:02,000\nOne\n\n\
    2\n00:01:03,500 --> 00:01:06,000\nTwo\n\n3\n00:02:00,000 --> 00:02:01,000\nThree\n\n";

#[test]
fn the_video_stops_and_the_lines_come_up_at_that_moment() {
    let rig = Rig::new("line_list", THREE_LINES);
    assert!(rig.timing().get_can_match());
    rig.match_line();
    assert!(rig.player.state().is_paused, "stopped at that moment");
    assert_eq!(rig.listed(), ["1:00 One", "1:03 Two", "2:00 Three"]);
    assert_eq!(rig.timing().get_line_now(), 1);
    assert!(!rig.timing().invoke_key("x".into(), false, false));
    assert_eq!(rig.player.state().delay_ms, 0, "the listed times stay true");
}

#[test]
fn the_chosen_line_is_moved_to_that_moment_and_the_video_goes_on() {
    let rig = Rig::new("line_choose", THREE_LINES);
    rig.match_line();
    rig.timing().invoke_choose_line(0);
    assert_eq!(rig.player.state().delay_ms, 5_000);
    assert!(!rig.player.state().is_paused, "and it goes on");
    assert_eq!(rig.timing().get_sentence().as_str(), "Subtitles 5 s later");
    assert!(rig.listed().is_empty());

    rig.match_line();
    assert_eq!(rig.listed(), ["1:05 One", "1:08 Two", "2:05 Three"]);
    assert_eq!(rig.timing().get_line_now(), 0, "moved with the delay");
}

/// The file belongs to a film that ran faster; matching a line or typing a delay keeps that.
#[test]
fn a_stretched_file_stays_stretched_when_a_line_is_matched_or_a_delay_typed() {
    let rig = Rig::new("line_stretched", THREE_LINES);
    let playback = rig.bridge.ctx.services.playback.as_ref().expect("a player");
    let delay = SubtitleDelay::NONE.at_speed(25.0 / 24.0);
    playback.set_subtitle_delay(delay).expect("stretched");
    rig.match_line();
    assert_eq!(rig.listed(), ["1:02 One", "1:06 Two", "2:05 Three"]);
    rig.timing().invoke_choose_line(0);
    assert_eq!(
        playback.subtitle_delay(),
        delay.with_ms(POSITION_MS - 62_500)
    );
    assert!(rig.timing().invoke_typed("-300".into()));
    assert_eq!(playback.subtitle_delay(), delay.with_ms(-300));
    rig.timing().invoke_reset();
    assert_eq!(playback.subtitle_delay(), SubtitleDelay::NONE);
}

#[test]
fn cancelling_changes_nothing_and_a_paused_video_stays_paused() {
    let rig = Rig::new("line_cancel", THREE_LINES);
    rig.player.state().is_paused = true;
    rig.match_line();
    rig.timing().invoke_cancel_match();
    assert!(rig.player.state().is_paused);
    assert_eq!(rig.player.state().delay_ms, 0);
    assert_eq!(rig.timing().get_lines().row_count(), 0);
}

#[test]
fn a_file_without_lines_says_so_and_the_video_goes_on() {
    let rig = Rig::new("line_none", "nothing in here");
    rig.match_line();
    assert!(!rig.player.state().is_paused);
    assert_eq!(rig.bridge.ui.get_player_feedback().as_str(), NO_LINES_TEXT);
}

#[test]
fn lines_that_come_after_the_player_was_closed_are_dropped() {
    let rig = Rig::new("line_late", THREE_LINES);
    rig.timing().invoke_match_line();
    exit_player(&rig.bridge.ctx, &rig.bridge.ui, None);
    // The reading ends in its own time; its answer finds no player.
    for _ in 0..40 {
        std::thread::sleep(Duration::from_millis(5));
        drain_events(&rig.bridge.ctx, &rig.bridge.ui);
    }
    assert_eq!(rig.timing().get_lines().row_count(), 0);
    assert!(rig.bridge.ctx.session.borrow().line_match.is_none());
}

#[test]
fn a_file_the_app_did_not_save_is_never_read() {
    let rig = Rig::new("line_foreign", THREE_LINES);
    rig.bridge.ctx.session.borrow_mut().ready_subtitles.clear();
    poll_player(&rig.bridge.ctx, &rig.bridge.ui);
    assert!(!rig.timing().get_can_match());
    rig.timing().invoke_match_line();
    assert!(rig.bridge.ctx.session.borrow().line_match.is_none());
    assert!(!rig.player.state().is_paused);
}

#[test]
fn line_at_is_the_last_one_that_started() {
    let lines: Vec<SubtitleLine> = [1_000, 2_000, 2_000, 5_000]
        .map(|start_ms| SubtitleLine {
            start_ms,
            end_ms: start_ms + 900,
            text: "x".to_owned(),
        })
        .to_vec();
    let plain = SubtitleDelay::NONE;
    assert_eq!(line_at(&lines, plain, 0), 0, "before the first line");
    assert_eq!(line_at(&lines, plain, 1_999), 0);
    assert_eq!(line_at(&lines, plain, 2_000), 2);
    assert_eq!(line_at(&lines, plain, 90_000), 3);
    let stretched = SubtitleDelay::from_ms(1_000).at_speed(1.5);
    assert_eq!(line_at(&lines, stretched, 8_499), 2);
    assert_eq!(line_at(&lines, stretched, 8_500), 3);
}
