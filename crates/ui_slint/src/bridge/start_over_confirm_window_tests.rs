//! Sources that can't skip ahead, on a real (headless) window with a recording player: where they
//! start, what the viewer is told, the question before a switch that would start the video over,
//! and jumps outside what is downloaded.

use std::sync::{Arc, Mutex};

use app_services::{Decoding, LinkHealth, PlaybackItem, PlaybackKind, SeekSupport};
use core_model::{PlayableLink, WatchProgress};
use playback_session::CheckedOpen;
use player_api::{PlaybackRequest, PlaybackStatus, PlayerError, Seeking, TimeRange, VideoPlayer};
use slint::ComponentHandle;
use storage::WatchProgressStore;

use super::{pick_source, wire_start_over_confirm};
use crate::bridge::player_seeking::may_jump;
use crate::bridge::stream_opening::start_selected;
use crate::bridge::test_bridge::TestBridge;
use crate::request_tickets::RequestKind;
use crate::StartOverConfirm;

const EIGHT_NINE: i64 = 489_200;
const THREE_TWENTY: i64 = 200_000;
const SEEKABLE: usize = 0;
const FROM_START_ONLY: usize = 1;

/// Records what it was asked to play and to seek; reports `downloaded` as already held.
#[derive(Default)]
struct RecordingPlayer {
    played: Mutex<Vec<PlaybackRequest>>,
    seeks: Mutex<Vec<i64>>,
    downloaded: Vec<TimeRange>,
}

impl VideoPlayer for RecordingPlayer {
    fn play(&self, request: &PlaybackRequest) -> Result<(), PlayerError> {
        self.played.lock().expect("played").push(request.clone());
        Ok(())
    }
    fn set_paused(&self, _: bool) -> Result<(), PlayerError> {
        Ok(())
    }
    fn seek_to(&self, position_ms: i64) -> Result<(), PlayerError> {
        self.seeks.lock().expect("seeks").push(position_ms);
        Ok(())
    }
    fn stop(&self) -> Result<(), PlayerError> {
        Ok(())
    }
    fn status(&self) -> PlaybackStatus {
        PlaybackStatus {
            downloaded: self.downloaded.clone(),
            ..PlaybackStatus::default()
        }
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

fn working(seek: SeekSupport) -> Option<LinkHealth> {
    Some(LinkHealth::Working {
        size_bytes: None,
        subtitles: Vec::new(),
        seek,
        decoding: Decoding::default(),
        flaw: None,
    })
}

/// A video with a seekable source (0) and one that can't skip ahead (1), playing the seekable one.
fn open_video(player: &Arc<RecordingPlayer>, label: &str) -> TestBridge {
    let bridge = TestBridge::with_player(label, Arc::clone(player) as Arc<dyn VideoPlayer>);
    wire_start_over_confirm(&bridge.ctx, &bridge.ui);
    let links = vec![
        (link("seekable"), working(SeekSupport::Seekable)),
        (link("whole"), working(SeekSupport::FromStartOnly)),
    ];
    let ticket = bridge.ctx.issue_ticket(RequestKind::Open);
    let mut session = bridge.ctx.session.borrow_mut();
    session.target = Some(item());
    session.links = links.iter().map(|(link, _)| link.clone()).collect();
    session.live.publish(CheckedOpen {
        links,
        play_index: Some(SEEKABLE),
        subtitles: Vec::new(),
    });
    session.selected = SEEKABLE;
    session.open_ticket = Some(ticket);
    drop(session);
    bridge.ui.set_player_open(true);
    bridge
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

fn played(player: &RecordingPlayer) -> Vec<(i64, Seeking)> {
    player
        .played
        .lock()
        .expect("played")
        .iter()
        .map(|request| (request.start_position_ms, request.seeking))
        .collect()
}

fn confirm_shown(bridge: &TestBridge) -> bool {
    bridge.ui.global::<StartOverConfirm>().get_shown()
}

#[test]
fn picking_a_source_that_cant_skip_ahead_past_five_minutes_asks_first() {
    let player = Arc::new(RecordingPlayer::default());
    let bridge = open_video(&player, "start_over_asks");
    bridge.ui.set_position_ms(EIGHT_NINE as f32);
    pick_source(&bridge.ctx, FROM_START_ONLY);
    assert!(confirm_shown(&bridge));
    assert!(
        played(&player).is_empty(),
        "nothing switches before the answer"
    );

    bridge.ui.global::<StartOverConfirm>().invoke_start_over();
    assert!(!confirm_shown(&bridge));
    assert_eq!(played(&player), [(0, Seeking::WithinDownloaded)]);
    assert_eq!(bridge.ctx.session.borrow().selected, FROM_START_ONLY);
    assert!(bridge
        .ui
        .get_notice()
        .contains("starting from the beginning"));
}

#[test]
fn cancel_keeps_the_playing_source() {
    let player = Arc::new(RecordingPlayer::default());
    let bridge = open_video(&player, "start_over_cancel");
    bridge.ui.set_position_ms(EIGHT_NINE as f32);
    pick_source(&bridge.ctx, FROM_START_ONLY);
    bridge.ui.global::<StartOverConfirm>().invoke_cancel();
    assert!(!confirm_shown(&bridge));
    assert!(played(&player).is_empty());
    assert_eq!(bridge.ctx.session.borrow().selected, SEEKABLE);
}

/// Deterministic interleaving: the question was asked, then another video was opened, then the
/// viewer pressed Start over. The answer belongs to the old video and is dropped.
#[test]
fn a_start_over_answer_for_a_video_no_longer_open_is_dropped() {
    let player = Arc::new(RecordingPlayer::default());
    let bridge = open_video(&player, "start_over_late");
    bridge.ui.set_position_ms(EIGHT_NINE as f32);
    pick_source(&bridge.ctx, FROM_START_ONLY);
    let next_video = bridge.ctx.issue_ticket(RequestKind::Open);
    bridge.ctx.session.borrow_mut().open_ticket = Some(next_video);
    bridge.ui.global::<StartOverConfirm>().invoke_start_over();
    assert!(
        played(&player).is_empty(),
        "the old video's answer switches nothing"
    );
    assert!(!confirm_shown(&bridge));
}

#[test]
fn picking_a_source_that_cant_skip_ahead_within_five_minutes_catches_up_at_once() {
    let player = Arc::new(RecordingPlayer::default());
    let bridge = open_video(&player, "start_over_catch_up");
    bridge.ui.set_position_ms(THREE_TWENTY as f32);
    pick_source(&bridge.ctx, FROM_START_ONLY);
    assert!(!confirm_shown(&bridge));
    assert_eq!(played(&player), [(THREE_TWENTY, Seeking::Anywhere)]);
    assert_eq!(
        bridge.ui.get_player_feedback().as_str(),
        "Can't skip ahead — catching up to 3:20"
    );
}

/// The open picked a source that can't skip ahead (nothing seekable worked) for a film left at
/// 8:09: it starts from the beginning at once, and the viewer is told why.
#[test]
fn the_opening_starts_over_on_a_source_that_cant_skip_ahead_and_says_so() {
    let player = Arc::new(RecordingPlayer::default());
    let bridge = open_video(&player, "start_over_resume");
    WatchProgressStore::new(Arc::clone(&bridge.database))
        .save(&WatchProgress {
            provider: item().provider,
            media_key: item().media_key,
            title: item().title,
            detail_url: item().detail_url,
            poster_url: None,
            season: None,
            episode: None,
            position_ms: EIGHT_NINE,
            duration_ms: 7_200_000,
            updated_at_ms: 1,
        })
        .expect("progress saved");
    start_selected(&bridge.ctx, &bridge.ui, FROM_START_ONLY);
    assert_eq!(played(&player), [(0, Seeking::WithinDownloaded)]);
    assert!(bridge
        .ui
        .get_notice()
        .starts_with("Only sources that can't skip ahead were found"));
}

#[test]
fn a_jump_outside_what_is_downloaded_is_refused_on_a_source_that_cant_skip_ahead() {
    let player = Arc::new(RecordingPlayer {
        downloaded: vec![TimeRange {
            start_ms: 0,
            end_ms: 90_000,
        }],
        ..RecordingPlayer::default()
    });
    let bridge = open_video(&player, "start_over_jump");
    bridge.ctx.session.borrow_mut().selected = FROM_START_ONLY;
    let playback = bridge.ctx.services.playback.clone().expect("a player");
    assert!(may_jump(&bridge.ctx, &playback, 60_000));
    assert!(!may_jump(&bridge.ctx, &playback, 600_000));
    assert_eq!(
        bridge.ui.get_player_feedback().as_str(),
        "Can't skip ahead — that part isn't loaded yet"
    );
    bridge.ctx.session.borrow_mut().selected = SEEKABLE;
    assert!(
        may_jump(&bridge.ctx, &playback, 600_000),
        "a seekable source jumps anywhere"
    );
}
