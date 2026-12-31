//! A source that fails in the player, on a real (headless) window with a recording player: it
//! stays broken for the rest of the video, in the Sources menu and for fallback, even when a later
//! check result says it works (a host over its download quota passed its check, then refused the
//! player seconds later).

use std::sync::{Arc, Mutex};

use app_services::{Decoding, LinkHealth, PlaybackItem, PlaybackKind, SeekSupport};
use core_model::PlayableLink;
use playback_session::CheckedOpen;
use player_api::{PlaybackRequest, PlaybackState, PlaybackStatus, PlayerError, VideoPlayer};
use slint::Model;

use super::react_to_status;
use crate::bridge::source_picker::show_sources;
use crate::bridge::stream_events::show_open_update;
use crate::bridge::test_bridge::TestBridge;
use crate::playback_watch::SourceCheck;

const QUOTA: usize = 0;
const FINE: usize = 1;

/// Records the address of every stream it was asked to play.
#[derive(Default)]
struct RecordingPlayer {
    played: Mutex<Vec<String>>,
}

impl VideoPlayer for RecordingPlayer {
    fn play(&self, request: &PlaybackRequest) -> Result<(), PlayerError> {
        self.played
            .lock()
            .expect("played")
            .push(request.url.clone());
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
}

fn link(name: &str) -> PlayableLink {
    PlayableLink {
        source: name.to_owned(),
        name: name.to_owned(),
        url: format!("https://{name}.test/film.mkv"),
        quality: 1080,
        link_type: "VIDEO".to_owned(),
        ..PlayableLink::default()
    }
}

/// Both sources checked working, as the open's check results say.
fn checked() -> CheckedOpen {
    let working = || {
        Some(LinkHealth::Working {
            size_bytes: None,
            subtitles: Vec::new(),
            seek: SeekSupport::Seekable,
            decoding: Decoding::default(),
            flaw: None,
        })
    };
    CheckedOpen {
        links: vec![(link("quota"), working()), (link("fine"), working())],
        play_index: Some(FINE),
        subtitles: Vec::new(),
    }
}

fn item() -> PlaybackItem {
    PlaybackItem {
        provider: "SampleCine".to_owned(),
        media_key: "https://samplecine.test/film".to_owned(),
        title: "Example Film".to_owned(),
        detail_url: "https://samplecine.test/film".to_owned(),
        poster_url: None,
        season: None,
        episode: None,
        next_episode: None,
        kind: PlaybackKind::Title,
    }
}

/// The player is open on `quota`, the source the viewer just picked.
fn playing_quota(player: &Arc<RecordingPlayer>, label: &str) -> TestBridge {
    let bridge = TestBridge::with_player(label, Arc::clone(player) as Arc<dyn VideoPlayer>);
    bridge.ui.set_player_open(true);
    show_open_update(&bridge.ctx, &bridge.ui, checked());
    let mut session = bridge.ctx.session.borrow_mut();
    session.target = Some(item());
    session.selected = QUOTA;
    drop(session);
    bridge
}

fn plays_of(player: &RecordingPlayer, name: &str) -> usize {
    let url = format!("https://{name}.test/film.mkv");
    let played = player.played.lock().expect("played");
    played.iter().filter(|played| **played == url).count()
}

fn menu_indexes(bridge: &TestBridge) -> Vec<i32> {
    bridge
        .ui
        .get_sources()
        .iter()
        .map(|row| row.index)
        .collect()
}

fn fail(bridge: &TestBridge) {
    let failed = PlaybackState::Failed("mpv error -13".to_owned());
    react_to_status(&bridge.ctx, &bridge.ui, &failed);
}

/// Deterministic interleaving: the source fails in the player, then a check result that still
/// calls it working arrives. It stays broken and out of the menu.
#[test]
fn a_source_that_failed_in_the_player_stays_out_of_the_menu_after_a_later_check_result() {
    let player = Arc::new(RecordingPlayer::default());
    let bridge = playing_quota(&player, "failed_source_menu");
    fail(&bridge);
    assert_eq!(bridge.ctx.session.borrow().selected, FINE);
    assert_eq!(menu_indexes(&bridge), [1], "hidden at once");

    show_open_update(&bridge.ctx, &bridge.ui, checked());
    assert_eq!(
        menu_indexes(&bridge),
        [1],
        "a later check does not bring it back"
    );
    assert_eq!(
        bridge.ctx.session.borrow().source_checks,
        [SourceCheck::Broken, SourceCheck::Working]
    );

    // The open's worker thread writes its own list straight into the shared snapshot.
    bridge.ctx.session.borrow().live.publish(checked());
    show_sources(&bridge.ctx);
    assert_eq!(menu_indexes(&bridge), [1], "nor does the open's own list");
}

/// After a check result calls the dead source working again, the next failure must not fall back
/// to it.
#[test]
fn fallback_never_returns_to_a_source_that_failed_in_the_player() {
    let player = Arc::new(RecordingPlayer::default());
    let bridge = playing_quota(&player, "failed_source_fallback");
    fail(&bridge);
    show_open_update(&bridge.ctx, &bridge.ui, checked());
    react_to_status(&bridge.ctx, &bridge.ui, &PlaybackState::Loading);
    fail(&bridge);
    assert_eq!(
        plays_of(&player, "quota"),
        0,
        "the dead source is not played again"
    );
    assert_eq!(plays_of(&player, "fine"), 1);
}

#[test]
fn a_new_video_forgets_the_failures_of_the_last_one() {
    let player = Arc::new(RecordingPlayer::default());
    let bridge = playing_quota(&player, "failed_source_reset");
    fail(&bridge);
    bridge.ctx.session.borrow_mut().reset_for_new_open();
    show_open_update(&bridge.ctx, &bridge.ui, checked());
    assert_eq!(menu_indexes(&bridge), [0, 1]);
}
