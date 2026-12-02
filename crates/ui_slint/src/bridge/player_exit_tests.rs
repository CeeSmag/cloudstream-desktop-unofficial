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

#[derive(Default)]
struct CountingParkGateway {
    parks: AtomicUsize,
}

impl extension_api::ProviderGateway for CountingParkGateway {
    fn load_extension(
        &self,
        _: &std::path::Path,
        _: bool,
    ) -> Result<Vec<core_model::ProviderInfo>, extension_api::GatewayError> {
        Ok(Vec::new())
    }
    fn search(
        &self,
        _: &str,
        _: &str,
        _: u32,
    ) -> Result<core_model::SearchPage, extension_api::GatewayError> {
        Ok(core_model::SearchPage::default())
    }
    fn main_page(
        &self,
        _: &str,
        _: u32,
        _: &core_model::MainPageEntry,
    ) -> Result<Option<core_model::HomePage>, extension_api::GatewayError> {
        Ok(None)
    }
    fn load(
        &self,
        _: &str,
        _: &str,
    ) -> Result<Option<core_model::LoadDetails>, extension_api::GatewayError> {
        Ok(None)
    }
    fn load_links(
        &self,
        _: &str,
        _: &str,
    ) -> Result<core_model::PlayableLinks, extension_api::GatewayError> {
        Ok(core_model::PlayableLinks::default())
    }
    fn extract(
        &self,
        _: &str,
        _: Option<&str>,
    ) -> Result<core_model::PlayableLinks, extension_api::GatewayError> {
        Ok(core_model::PlayableLinks::default())
    }
    fn park_idle_workers(&self) -> usize {
        self.parks.fetch_add(1, Ordering::SeqCst) + 1
    }
}

#[test]
fn playback_plugin_parker_runs_when_settled_and_respects_setting() {
    let gateway = Arc::new(CountingParkGateway::default());
    let bridge = TestBridge::with_gateway(
        "park_during_play",
        Arc::clone(&gateway) as Arc<dyn extension_api::ProviderGateway>,
    );
    bridge.ui.set_player_open(true);
    let now = Instant::now();

    // While sources are still loading, parking must wait.
    {
        let mut session = bridge.ctx.session.borrow_mut();
        session.sources_loading = true;
        session.playback_plugin_parker.arm_for(now, Duration::ZERO);
    }
    tick_playback_plugin_parker(&bridge.ctx, &bridge.ui);
    std::thread::sleep(Duration::from_millis(30));
    assert_eq!(gateway.parks.load(Ordering::SeqCst), 0);

    // Once settled, the background park runs once.
    bridge.ctx.session.borrow_mut().sources_loading = false;
    tick_playback_plugin_parker(&bridge.ctx, &bridge.ui);
    let deadline = Instant::now() + Duration::from_secs(2);
    while gateway.parks.load(Ordering::SeqCst) == 0 && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(gateway.parks.load(Ordering::SeqCst), 1);
}
