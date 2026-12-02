use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use core_model::{PlayableLink, SubtitleTrack};
use player_api::{PlaybackRequest, PlaybackStatus, PlayerError, VideoPlayer};
use slint::Model;

use super::*;
use crate::bridge::test_bridge::TestBridge;

#[derive(Default)]
struct CountingPlayer {
    stops: AtomicUsize,
    releases: AtomicUsize,
}

impl VideoPlayer for CountingPlayer {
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
        self.stops.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }
    fn status(&self) -> PlaybackStatus {
        PlaybackStatus::default()
    }
    fn release(&self) {
        self.releases.fetch_add(1, Ordering::SeqCst);
    }
}

#[test]
fn exit_player_clears_session_and_ui_models_and_arms_reaper() {
    let player = Arc::new(CountingPlayer::default());
    let bridge =
        TestBridge::with_player("exit_clears", Arc::clone(&player) as Arc<dyn VideoPlayer>);
    bridge.ui.set_player_open(true);
    {
        let mut session = bridge.ctx.session.borrow_mut();
        session.links.push(PlayableLink::default());
        session.ready_subtitles.push(SubtitleTrack {
            lang: "English".into(),
            url: "/tmp/en.vtt".into(),
            headers: None,
        });
        session.episode_data = "payload".into();
    }

    exit_player(&bridge.ctx, &bridge.ui, None);

    assert!(!bridge.ui.get_player_open());
    assert_eq!(bridge.ui.get_sources().row_count(), 0);
    assert_eq!(player.stops.load(Ordering::SeqCst), 1);
    assert_eq!(
        player.releases.load(Ordering::SeqCst),
        0,
        "libmpv stays warm during the 60s grace window"
    );
    let session = bridge.ctx.session.borrow();
    assert!(session.links.is_empty());
    assert!(session.ready_subtitles.is_empty());
    assert!(session.episode_data.is_empty());
}

#[test]
fn idle_reaper_releases_player_once_due_unless_cancelled() {
    let player = Arc::new(CountingPlayer::default());
    let bridge =
        TestBridge::with_player("exit_reaper", Arc::clone(&player) as Arc<dyn VideoPlayer>);
    let now = Instant::now();
    bridge
        .ctx
        .session
        .borrow_mut()
        .idle_player_reaper
        .arm_for(now, Duration::ZERO);
    cancel_idle_teardown(&bridge.ctx);
    tick_idle_player_reaper(&bridge.ctx, &bridge.ui);
    std::thread::sleep(Duration::from_millis(30));
    assert_eq!(player.releases.load(Ordering::SeqCst), 0, "cancelled");

    bridge
        .ctx
        .session
        .borrow_mut()
        .idle_player_reaper
        .arm_for(now, Duration::ZERO);
    tick_idle_player_reaper(&bridge.ctx, &bridge.ui);
    let deadline = Instant::now() + Duration::from_secs(2);
    while player.releases.load(Ordering::SeqCst) == 0 && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(player.releases.load(Ordering::SeqCst), 1);
}
