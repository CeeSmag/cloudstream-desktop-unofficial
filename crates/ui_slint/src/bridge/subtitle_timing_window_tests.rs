use std::sync::{Arc, Mutex, PoisonError};

use app_services::{PlaybackItem, PlaybackKind};
use core_model::PlayableLink;
use player_api::{MediaTrack, PlaybackRequest, PlaybackStatus, PlayerError, VideoPlayer};
use slint::platform::WindowEvent;
use slint::SharedString;

use super::*;
use crate::bridge::player_exit::exit_player;
use crate::bridge::player_polling::poll_player;
use crate::bridge::stream_opening::{start_selected, switch_source};
use crate::bridge::test_bridge::TestBridge;

/// A player with one subtitle track that remembers the delay it was told.
#[derive(Default)]
struct DelayPlayer {
    delays: Mutex<Vec<i64>>,
    subtitles_off: std::sync::atomic::AtomicBool,
}

impl DelayPlayer {
    fn delay(&self) -> i64 {
        let delays = self.delays.lock().unwrap_or_else(PoisonError::into_inner);
        delays.last().copied().unwrap_or(0)
    }
}

impl VideoPlayer for DelayPlayer {
    fn play(&self, _: &PlaybackRequest) -> Result<(), PlayerError> {
        Ok(())
    }
    fn set_paused(&self, _: bool) -> Result<(), PlayerError> {
        Ok(())
    }
    fn seek_to(&self, _: i64) -> Result<(), PlayerError> {
        Ok(())
    }
    fn stop(&self) -> Result<(), PlayerError> {
        Ok(())
    }
    fn status(&self) -> PlaybackStatus {
        PlaybackStatus::default()
    }
    fn tracks(&self) -> Vec<MediaTrack> {
        let is_off = self.subtitles_off.load(std::sync::atomic::Ordering::SeqCst);
        vec![MediaTrack {
            id: 1,
            kind: TrackKind::Subtitle,
            language: "eng".to_owned(),
            title: String::new(),
            selected: !is_off,
            external: false,
        }]
    }
    fn set_subtitle_delay(&self, delay: SubtitleDelay) -> Result<(), PlayerError> {
        let mut delays = self.delays.lock().unwrap_or_else(PoisonError::into_inner);
        delays.push(delay.ms());
        Ok(())
    }
}

fn episode(media_key: &str) -> PlaybackItem {
    PlaybackItem {
        provider: "SampleCine".to_owned(),
        title: "Example Show".to_owned(),
        media_key: media_key.to_owned(),
        detail_url: "https://show.test/1".to_owned(),
        poster_url: None,
        season: None,
        episode: None,
        next_episode: None,
        kind: PlaybackKind::Title,
    }
}

/// A window that plays the first of two sources of `ep1`, wired as the app wires it.
fn playing(label: &str) -> (TestBridge, Arc<DelayPlayer>) {
    let player = Arc::new(DelayPlayer::default());
    let bridge = TestBridge::with_player(label, Arc::clone(&player) as Arc<dyn VideoPlayer>);
    wire_subtitle_timing(&bridge.ctx, &bridge.ui);
    {
        let mut session = bridge.ctx.session.borrow_mut();
        session.links = ["https://a.test/1", "https://b.test/2"]
            .map(|url| PlayableLink {
                url: url.to_owned(),
                ..PlayableLink::default()
            })
            .to_vec();
    }
    bridge.ui.set_starting(false);
    open(&bridge, "ep1");
    (bridge, player)
}

fn open(bridge: &TestBridge, media_key: &str) {
    bridge.ctx.session.borrow_mut().target = Some(episode(media_key));
    start_selected(&bridge.ctx, &bridge.ui, 0);
    bridge.ui.set_player_open(true);
    poll_player(&bridge.ctx, &bridge.ui);
}

fn timing(bridge: &TestBridge) -> SubtitleTiming<'_> {
    bridge.ui.global::<SubtitleTiming>()
}

/// Presses a key on the window, as the keyboard does.
fn press(bridge: &TestBridge, text: &str) {
    // Lays the window out: a player just opened takes the keyboard when it is made.
    let _ = bridge.ui.window().take_snapshot();
    let text = SharedString::from(text);
    let window = bridge.ui.window();
    window.dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
    window.dispatch_event(WindowEvent::KeyReleased { text });
}

fn press_with_shift(bridge: &TestBridge, text: &str) {
    let shift = SharedString::from(slint::platform::Key::Shift);
    let window = bridge.ui.window();
    window.dispatch_event(WindowEvent::KeyPressed {
        text: shift.clone(),
    });
    press(bridge, text);
    window.dispatch_event(WindowEvent::KeyReleased { text: shift });
}

#[test]
fn the_keys_move_the_subtitles_and_the_pop_up_says_so() {
    let (bridge, player) = playing("timing_keys");
    press(&bridge, "x");
    press(&bridge, "x");
    assert_eq!(player.delay(), 200);
    let text = bridge.ui.get_player_feedback();
    assert_eq!(text.as_str(), "Subtitles 200 ms later");
    press(&bridge, "z");
    press_with_shift(&bridge, "Z");
    assert_eq!(player.delay(), -900);
    let text = bridge.ui.get_player_feedback();
    assert_eq!(text.as_str(), "Subtitles 900 ms earlier");
    assert_eq!(timing(&bridge).get_value().as_str(), "900 ms earlier");
}

#[test]
fn the_panel_types_an_exact_value_resets_and_needs_no_pop_up() {
    let (bridge, player) = playing("timing_panel");
    bridge.ui.set_player_open_panel(TIMING_PANEL);
    let shown = bridge.ui.get_player_feedback_count();
    assert!(timing(&bridge).invoke_typed("-1250".into()));
    assert_eq!(player.delay(), -1_250);
    assert_eq!(
        timing(&bridge).get_sentence().as_str(),
        "Subtitles 1.25 s earlier"
    );
    assert!(!timing(&bridge).invoke_typed("soon".into()));
    assert_eq!(player.delay(), -1_250, "no number, no change");
    timing(&bridge).invoke_move(1_000);
    assert_eq!(timing(&bridge).get_ms_text().as_str(), "-250");
    timing(&bridge).invoke_reset();
    assert_eq!(player.delay(), 0);
    assert!(!timing(&bridge).get_moved());
    assert_eq!(bridge.ui.get_player_feedback_count(), shown);
}

#[test]
fn the_panels_buttons_are_reached_with_the_tab_key_and_z_still_works_there() {
    let (bridge, player) = playing("timing_tab");
    bridge.ui.set_player_open_panel(TIMING_PANEL);
    let mut stops = 0;
    while player.delay() == 0 {
        press(&bridge, "\t");
        press(&bridge, "\n");
        stops += 1;
        assert!(stops <= 3, "no button within reach of the Tab key");
    }
    assert_eq!(player.delay().abs(), 1_000, "the panel's first button");
    let before = player.delay();
    press(&bridge, "\t");
    press(&bridge, "z");
    assert_eq!(player.delay(), before - 100);
}

#[test]
fn another_source_keeps_the_delay_and_the_next_episode_or_closing_drops_it() {
    let (bridge, player) = playing("timing_lasts");
    timing(&bridge).invoke_move(300);
    switch_source(&bridge.ctx, 1);
    poll_player(&bridge.ctx, &bridge.ui);
    assert_eq!(player.delay(), 300);
    assert_eq!(timing(&bridge).get_value().as_str(), "300 ms later");
    open(&bridge, "ep2");
    assert_eq!(player.delay(), 0);
    assert_eq!(timing(&bridge).get_value().as_str(), "Normal");
    timing(&bridge).invoke_move(300);
    exit_player(&bridge.ctx, &bridge.ui, None);
    assert_eq!(player.delay(), 0);
    assert!(!timing(&bridge).get_moved());
}

#[test]
fn with_subtitles_off_nothing_is_moved_and_the_viewer_is_told() {
    let (bridge, player) = playing("timing_off");
    player
        .subtitles_off
        .store(true, std::sync::atomic::Ordering::SeqCst);
    poll_player(&bridge.ctx, &bridge.ui);
    assert!(!timing(&bridge).get_available());
    timing(&bridge).invoke_move(300);
    assert_eq!(player.delay(), 0);
    assert_eq!(bridge.ui.get_player_feedback().as_str(), NO_SUBTITLES_TEXT);
}
