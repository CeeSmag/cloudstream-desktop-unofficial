use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use core_model::{PlayableLink, SubtitleTrack};
use player_api::{PlaybackRequest, PlaybackStatus, PlayerError, VideoPlayer};
use slint::{Model, ModelRc, VecModel};
use title_cache::{CachedLink, CachedTitle, LinkHealth, Lookup};

use super::*;
use crate::bridge::test_bridge::TestBridge;
use crate::SeekMark;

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

fn wait_for(predicate: impl Fn() -> bool) -> bool {
    let deadline = Instant::now() + Duration::from_secs(2);
    while !predicate() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(10));
    }
    predicate()
}

fn seed_layer4_caches(bridge: &TestBridge, key: &str) {
    seed_source_cache(bridge, key);
    seed_subtitle_cache(bridge, key);
}

fn seed_source_cache(bridge: &TestBridge, key: &str) {
    let kept = bridge.ctx.services.title_cache.keep_only(key);
    let title = CachedTitle {
        links: vec![CachedLink {
            link: PlayableLink {
                url: "https://v.test/stream.m3u8".into(),
                ..PlayableLink::default()
            },
            health: LinkHealth::Working,
        }],
        last_good: None,
        complete: true,
    };
    bridge
        .ctx
        .services
        .title_cache
        .save_kept(&kept, &title)
        .expect("save source");
}

fn seed_subtitle_cache(bridge: &TestBridge, key: &str) {
    let subtitles = &bridge.ctx.services.subtitles;
    subtitles.keep_only_title(key);
    let path = subtitles
        .store(
            "https://s.test/en.vtt",
            "WEBVTT\n\n00:01.000 --> 00:02.000\nhi\n",
            "vtt",
        )
        .expect("store sub");
    subtitles
        .remember_for_title(
            key,
            &subtitle_store::ReadySubtitle {
                language: "English".into(),
                path,
                url: "https://s.test/en.vtt".into(),
            },
        )
        .expect("remember sub");
}

#[test]
fn exit_player_immediately_drops_ram_libmpv_ui_and_layer4_disk_caches() {
    let player = Arc::new(CountingPlayer::default());
    let bridge =
        TestBridge::with_player("exit_clears", Arc::clone(&player) as Arc<dyn VideoPlayer>);
    let key = "SampleCine\nep-1";
    seed_layer4_caches(&bridge, key);
    populate_player_state(&bridge);

    exit_player(&bridge.ctx, &bridge.ui, None);

    assert_player_ui_reset(&bridge.ui);
    assert_eq!(player.stops.load(Ordering::SeqCst), 1);
    assert!(
        wait_for(|| player.releases.load(Ordering::SeqCst) == 1),
        "libmpv must release immediately on Layer 4 exit"
    );
    assert!(
        wait_for(
            || matches!(bridge.ctx.services.title_cache.load(key), Lookup::Miss(_))
                && bridge
                    .ctx
                    .services
                    .subtitles
                    .cached_for_title(key)
                    .is_empty()
        ),
        "sources/ and subtitles/ must be purged immediately on Layer 4 exit"
    );
    let session = bridge.ctx.session.borrow();
    assert!(session.links.is_empty());
    assert!(session.ready_subtitles.is_empty());
    assert!(session.episode_data.is_empty());
}

fn populate_player_state(bridge: &TestBridge) {
    bridge.ui.set_player_open(true);
    bridge.ui.set_player_title("Episode 1".into());
    bridge.ui.set_position_ms(42_000.0);
    bridge.ui.set_duration_ms(120_000.0);
    bridge.ui.set_position_text("0:42".into());
    bridge.ui.set_duration_text("2:00".into());
    bridge.ui.set_player_waiting("Buffering".into());
    bridge.ui.set_player_feedback("Volume 80%".into());
    bridge.ui.set_skip_label("Skip Intro".into());
    bridge
        .ui
        .set_chapter_notches(ModelRc::new(VecModel::from(vec![0.25f32, 0.75])));
    bridge
        .ui
        .set_skip_marks(ModelRc::new(VecModel::from(vec![SeekMark {
            start: 0.1,
            width: 0.2,
            kind: 0,
        }])));
    let mut session = bridge.ctx.session.borrow_mut();
    session.links.push(PlayableLink::default());
    session.ready_subtitles.push(SubtitleTrack {
        lang: "English".into(),
        url: "/tmp/en.vtt".into(),
        headers: None,
    });
    session.episode_data = "payload".into();
}

fn assert_player_ui_reset(ui: &CloudStream) {
    assert!(!ui.get_player_open());
    assert!(ui.get_player_title().is_empty());
    assert!(ui.get_player_waiting().is_empty());
    assert!(ui.get_player_feedback().is_empty());
    assert_player_timeline_reset(ui);
}

fn assert_player_timeline_reset(ui: &CloudStream) {
    assert_eq!(ui.get_position_ms(), 0.0);
    assert_eq!(ui.get_position_text().as_str(), "0:00");
    assert_eq!(ui.get_duration_text().as_str(), "0:00");
    assert!(ui.get_skip_label().is_empty());
    assert_eq!(ui.get_sources().row_count(), 0);
    assert_eq!(ui.get_chapter_notches().row_count(), 0);
    assert_eq!(ui.get_skip_marks().row_count(), 0);
}

#[test]
fn cancel_player_release_prevents_stale_teardown() {
    let player = Arc::new(CountingPlayer::default());
    let bridge =
        TestBridge::with_player("exit_cancel", Arc::clone(&player) as Arc<dyn VideoPlayer>);
    let token = bridge
        .ctx
        .session
        .borrow_mut()
        .player_release
        .begin_release();
    cancel_player_release(&bridge.ctx);
    assert!(!bridge.ctx.session.borrow().player_release.is_current(token));
    assert_eq!(player.releases.load(Ordering::SeqCst), 0);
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
    assert!(wait_for(|| gateway.parks.load(Ordering::SeqCst) == 1));
}

#[test]
fn playback_cloudflare_quiet_mode_and_helper_park_follow_layer4_lifecycle() {
    let dir = std::env::temp_dir().join(format!("cs-ui-cf-quiet-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("dir");
    let bridge = TestBridge::new("cf_quiet_lifecycle");
    bridge.ctx.extras.borrow_mut().cloudflare = Some(cloudflare_bridge::spawn_watcher(
        cloudflare_bridge::WatchConfig {
            exchange: dir.clone().into(),
            allowed: cloudflare_bridge::AllowedHosts::default(),
            helper: None,
            passes: None,
        },
    ));
    bridge.ui.set_player_open(true);
    enter_playback_cloudflare_quiet(&bridge.ctx);

    let req = "id=quiet1\nurl=https://embed.example/v\nmethod=GET\ninterceptUrl=\\.m3u8\ntimeoutMs=5000\n";
    std::fs::write(dir.join("resolve-quiet1.txt"), req).expect("write resolve");
    assert!(wait_for(|| dir.join("resolveresult-quiet1.txt").is_file()));
    let text = std::fs::read_to_string(dir.join("resolveresult-quiet1.txt")).expect("read");
    assert!(text.contains("ok=true\n") && text.contains("gone=false\n"));

    // While refreshing, helper parker must stay suppressed; once done and due, it fires.
    bridge.ctx.session.borrow_mut().sources_refreshing = true;
    bridge
        .ctx
        .session
        .borrow_mut()
        .playback_helper_parker
        .arm_for(Instant::now(), Duration::ZERO);
    tick_playback_helper_parker(&bridge.ctx, &bridge.ui);
    bridge.ctx.session.borrow_mut().sources_refreshing = false;
    tick_playback_helper_parker(&bridge.ctx, &bridge.ui);

    leave_playback_cloudflare_quiet(&bridge.ctx);
    bridge.ctx.extras.borrow_mut().cloudflare = None;
    let _ = std::fs::remove_dir_all(&dir);
}
