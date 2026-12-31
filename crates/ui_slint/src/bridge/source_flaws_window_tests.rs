//! A source that turns out to have no sound, or to be another video, on a real (headless) window
//! with a scripted player: when the app goes on to another one, when it only tells, and what
//! stays of the viewer's place.

use std::sync::{Arc, Mutex};

use app_services::{
    Decoding, ExpectedLength, LinkHealth, NextEpisode, PlaybackItem, PlaybackKind, SeekSupport,
    SourceFlaw,
};
use core_model::{PlayableLink, WatchProgress};
use playback_session::CheckedOpen;
use player_api::{
    PlaybackRequest, PlaybackState, PlaybackStatus, PlayerError, PlayerNotice, VideoPlayer,
};
use storage::{ResumeStore, WatchProgressStore};

use super::expected_length_of;
use crate::bridge::player_exit::exit_player;
use crate::bridge::player_polling::poll_player;
use crate::bridge::stream_events::show_open_update;
use crate::bridge::stream_opening::{start_selected, switch_source};
use crate::bridge::test_bridge::TestBridge;
use crate::ui_events::EpisodeRow;

const MINUTE: i64 = 60_000;
const EPISODE: &str = "https://samplecine.test/show/1";

/// Plays nothing: records what it was asked to play and says what the test wants.
#[derive(Default)]
struct ScriptedPlayer {
    played: Mutex<Vec<(String, i64)>>,
    status: Mutex<PlaybackStatus>,
    notices: Mutex<Vec<PlayerNotice>>,
}

impl ScriptedPlayer {
    /// Names (the hosts) of the sources played so far, with where each started.
    fn played(&self) -> Vec<(String, i64)> {
        self.played.lock().expect("played").clone()
    }

    fn report(&self, state: PlaybackState, position_ms: i64, length_ms: i64) {
        *self.status.lock().expect("status") = PlaybackStatus {
            state,
            position_ms,
            duration_ms: length_ms,
            is_length_known: true,
            has_video: true,
            ..PlaybackStatus::default()
        };
    }

    fn say_no_sound(&self) {
        self.notices
            .lock()
            .expect("notices")
            .push(PlayerNotice::NoSound);
    }
}

impl VideoPlayer for ScriptedPlayer {
    fn play(&self, request: &PlaybackRequest) -> Result<(), PlayerError> {
        let host = request.url.trim_start_matches("https://");
        let name = host.split('.').next().unwrap_or_default().to_owned();
        let start = request.start_position_ms;
        self.played.lock().expect("played").push((name, start));
        self.report(PlaybackState::Loading, 0, 0);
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
        self.status.lock().expect("status").clone()
    }
    fn take_notices(&self) -> Vec<PlayerNotice> {
        std::mem::take(&mut *self.notices.lock().expect("notices"))
    }
}

fn link(name: &str, quality: i32) -> PlayableLink {
    PlayableLink {
        source: name.to_owned(),
        name: name.to_owned(),
        url: format!("https://{name}.test/video.mp4"),
        quality,
        link_type: "VIDEO".to_owned(),
        ..PlayableLink::default()
    }
}

fn working(flaw: Option<SourceFlaw>) -> Option<LinkHealth> {
    Some(LinkHealth::Working {
        size_bytes: None,
        subtitles: Vec::new(),
        seek: SeekSupport::Seekable,
        decoding: Decoding::default(),
        flaw,
    })
}

/// Sources the check found nothing wrong with, the best picture first.
fn open_of(names: &[&str]) -> CheckedOpen {
    let quality = |at: usize| 1080 - i32::try_from(at).expect("few") * 100;
    CheckedOpen {
        links: names
            .iter()
            .enumerate()
            .map(|(at, name)| (link(name, quality(at)), working(None)))
            .collect(),
        play_index: Some(0),
        subtitles: Vec::new(),
    }
}

fn item(kind: PlaybackKind) -> PlaybackItem {
    PlaybackItem {
        provider: "SampleCine".to_owned(),
        media_key: EPISODE.to_owned(),
        title: "Example Show".to_owned(),
        detail_url: "https://samplecine.test/show".to_owned(),
        poster_url: None,
        season: Some(1),
        episode: Some(1),
        next_episode: Some(NextEpisode {
            media_key: "https://samplecine.test/show/2".to_owned(),
            season: Some(1),
            episode: Some(2),
        }),
        kind,
    }
}

struct Rig {
    bridge: TestBridge,
    player: Arc<ScriptedPlayer>,
}

impl Rig {
    /// The app opened an episode with these sources and started the first.
    fn playing(label: &str, open: CheckedOpen) -> Self {
        Self::playing_kind(label, open, PlaybackKind::Title)
    }

    fn playing_kind(label: &str, open: CheckedOpen, kind: PlaybackKind) -> Self {
        let rig = Self::opened(label, open, kind);
        start_selected(&rig.bridge.ctx, &rig.bridge.ui, 0);
        rig
    }

    fn opened(label: &str, open: CheckedOpen, kind: PlaybackKind) -> Self {
        let player = Arc::new(ScriptedPlayer::default());
        let speaker = Arc::clone(&player) as Arc<dyn VideoPlayer>;
        let bridge = TestBridge::with_player(label, speaker);
        {
            let mut session = bridge.ctx.session.borrow_mut();
            session.target = Some(item(kind));
            if kind == PlaybackKind::Title {
                session.expected_length = ExpectedLength::of_title("TvSeries", true, None);
            }
        }
        show_open_update(&bridge.ctx, &bridge.ui, open);
        bridge.ui.set_player_open(true);
        Self { bridge, player }
    }

    /// The player says this about the stream, and the screen looks.
    fn sees(&self, state: PlaybackState, position_ms: i64, length_ms: i64) {
        self.player.report(state, position_ms, length_ms);
        poll_player(&self.bridge.ctx, &self.bridge.ui);
    }

    /// The stream plays at `position_ms` and turns out to be silent.
    fn is_silent_at(&self, position_ms: i64) {
        self.player.say_no_sound();
        self.sees(PlaybackState::Playing, position_ms, 45 * MINUTE);
    }

    fn names(&self) -> Vec<String> {
        let played = self.player.played();
        played.into_iter().map(|(name, _)| name).collect()
    }

    fn told(&self) -> String {
        self.bridge.ui.get_notice().to_string()
    }
}

#[test]
fn a_silent_source_the_app_chose_is_left_for_the_best_one_at_the_same_position() {
    let mut open = open_of(&["silent", "flawed", "small", "best"]);
    open.links[1].1 = working(Some(SourceFlaw::NoSound));
    open.links[3].0.quality = 1080;
    let rig = Rig::playing("flaw_silent", open);
    rig.sees(PlaybackState::Playing, 1_000, 45 * MINUTE);
    assert_eq!(rig.names(), ["silent"], "nothing is wrong yet");
    rig.is_silent_at(3_000);
    assert_eq!(
        rig.player.played(),
        [("silent".to_owned(), 0), ("best".to_owned(), 3_000)]
    );
    assert_eq!(
        rig.told(),
        "That source had no sound, so another source plays now"
    );
    assert_eq!(rig.bridge.ctx.session.borrow().selected, 3);
}

#[test]
fn a_source_the_viewer_picked_is_never_left() {
    let rig = Rig::playing("flaw_viewer", open_of(&["fine", "silent", "other"]));
    switch_source(&rig.bridge.ctx, 1);
    rig.is_silent_at(3_000);
    rig.sees(PlaybackState::Playing, 4_000, 45 * MINUTE);
    assert_eq!(rig.names(), ["fine", "silent"]);
    assert_eq!(rig.told(), "This source has no sound");
    // A better source that is checked only now changes nothing either.
    let more = open_of(&["fine", "silent", "other", "late"]);
    show_open_update(&rig.bridge.ctx, &rig.bridge.ui, more);
    assert_eq!(rig.names(), ["fine", "silent"]);
}

#[test]
fn a_video_that_is_silent_everywhere_is_changed_twice_and_then_stays() {
    let rig = Rig::playing("flaw_limit", open_of(&["a", "b", "c", "d", "e"]));
    for position in 1..=5 {
        rig.is_silent_at(position * 3_000);
    }
    assert_eq!(rig.names(), ["a", "b", "c"]);
    assert_eq!(rig.told(), "This source has no sound");
}

#[test]
fn another_video_is_left_for_the_title_where_the_viewer_wanted_to_be() {
    let rig = Rig::opened(
        "flaw_notice",
        open_of(&["notice", "episode"]),
        PlaybackKind::Title,
    );
    save_forty_minutes(&rig);
    start_selected(&rig.bridge.ctx, &rig.bridge.ui, 0);
    // Its length is known before the jump to the saved place, which lies past its end.
    rig.sees(PlaybackState::Playing, 0, 22_000);
    let forty = 40 * MINUTE;
    assert_eq!(
        rig.player.played(),
        [("notice".to_owned(), forty), ("episode".to_owned(), forty)]
    );
    assert_eq!(
        rig.told(),
        "That video was only 22 seconds long, so another source plays now"
    );
    assert!(rig.bridge.ui.get_player_open(), "nothing ended");
}

#[test]
fn the_only_source_plays_although_it_is_another_video_and_does_not_count() {
    let rig = Rig::opened("flaw_only", open_of(&["notice"]), PlaybackKind::Title);
    save_forty_minutes(&rig);
    start_selected(&rig.bridge.ctx, &rig.bridge.ui, 0);
    rig.sees(PlaybackState::Playing, 2_000, 22_000);
    assert_eq!(rig.names(), ["notice"]);
    assert_eq!(
        rig.told(),
        "This video is only 22 seconds long, so it is probably not this episode"
    );
    rig.sees(PlaybackState::Playing, 21_000, 22_000);
    rig.sees(PlaybackState::Ended, 22_000, 22_000);
    assert_eq!(rig.names(), ["notice"], "no jump to the next episode");
    assert!(!rig.bridge.ui.get_player_open(), "it is over");
    let progress = WatchProgressStore::new(Arc::clone(&rig.bridge.database));
    let saved = progress.get("SampleCine", EPISODE).expect("get");
    assert_eq!(saved.map(|entry| entry.position_ms), Some(40 * MINUTE));
    let resume = ResumeStore::new(Arc::clone(&rig.bridge.database));
    let pointer = resume.get("SampleCine", "https://samplecine.test/show");
    assert_eq!(pointer.expect("get"), None, "nothing was moved on");
}

/// The episode was left at 40 minutes; its first source is asked for and has shown nothing yet.
fn loading_from_forty_minutes(label: &str) -> Rig {
    let rig = Rig::opened(label, open_of(&["first", "second"]), PlaybackKind::Title);
    save_forty_minutes(&rig);
    start_selected(&rig.bridge.ctx, &rig.bridge.ui, 0);
    rig.sees(PlaybackState::Loading, 0, 0);
    rig
}

fn assert_both_from_forty_minutes_and_kept(rig: &Rig) {
    let forty = 40 * MINUTE;
    assert_eq!(
        rig.player.played(),
        [("first".to_owned(), forty), ("second".to_owned(), forty)]
    );
    exit_player(&rig.bridge.ctx, &rig.bridge.ui, None);
    let progress = WatchProgressStore::new(Arc::clone(&rig.bridge.database));
    let saved = progress.get("SampleCine", EPISODE).expect("get");
    assert_eq!(saved.map(|entry| entry.position_ms), Some(forty));
}

#[test]
fn a_source_that_fails_before_it_plays_is_followed_at_the_saved_place() {
    // Also what the player says of a clip that is over before the saved place.
    let rig = loading_from_forty_minutes("place_failed");
    rig.sees(PlaybackState::Failed("mpv error -13".to_owned()), 0, 0);
    assert_both_from_forty_minutes_and_kept(&rig);
}

#[test]
fn a_source_changed_while_it_loads_is_followed_at_the_saved_place() {
    let rig = loading_from_forty_minutes("place_changed");
    switch_source(&rig.bridge.ctx, 1);
    assert_both_from_forty_minutes_and_kept(&rig);
}

/// The start of a video is a place like any other once it was on screen.
#[test]
fn a_source_changed_at_the_very_start_goes_on_there() {
    let rig = loading_from_forty_minutes("place_start");
    rig.sees(PlaybackState::Playing, 40 * MINUTE, 45 * MINUTE);
    rig.sees(PlaybackState::Playing, 0, 45 * MINUTE);
    switch_source(&rig.bridge.ctx, 1);
    let played = rig.player.played();
    assert_eq!(played.last(), Some(&("second".to_owned(), 0)));
}

/// Where the viewer left the episode, from a source of the right length.
fn save_forty_minutes(rig: &Rig) {
    let item = item(PlaybackKind::Title);
    WatchProgressStore::new(Arc::clone(&rig.bridge.database))
        .save(&WatchProgress {
            provider: item.provider,
            media_key: item.media_key,
            title: item.title,
            detail_url: item.detail_url,
            poster_url: None,
            position_ms: 40 * MINUTE,
            duration_ms: 45 * MINUTE,
            updated_at_ms: 1,
            season: Some(1),
            episode: Some(1),
        })
        .expect("saved");
}

#[test]
fn a_file_of_a_whole_season_is_left_for_the_episode() {
    let rig = Rig::playing("flaw_season", open_of(&["season", "episode"]));
    rig.sees(PlaybackState::Playing, 3_000, 380 * MINUTE);
    assert_eq!(rig.names(), ["season", "episode"]);
}

#[test]
fn a_file_of_a_whole_season_that_is_the_only_source_is_explained() {
    let rig = Rig::playing("flaw_season_only", open_of(&["season"]));
    rig.sees(PlaybackState::Playing, 3_000, 380 * MINUTE);
    assert_eq!(rig.names(), ["season"]);
    assert_eq!(
        rig.told(),
        "This file is 6 h 20 min long. It may hold several episodes"
    );
}

/// Deterministic interleaving: the only checked source plays and is silent; the first good one
/// passes its check a moment later.
#[test]
fn a_better_source_that_is_checked_later_takes_over_from_a_flawed_one() {
    let mut open = open_of(&["silent", "late"]);
    open.links[1].1 = None;
    let rig = Rig::playing("flaw_late", open);
    rig.is_silent_at(3_000);
    assert_eq!(rig.names(), ["silent"], "nothing else is known to work");
    let checked = open_of(&["silent", "late"]);
    show_open_update(&rig.bridge.ctx, &rig.bridge.ui, checked);
    assert_eq!(rig.names(), ["silent", "late"]);
}

/// The check can be wrong about sound (a playlist that forgets to name its audio): what the
/// player hears counts.
#[test]
fn a_source_the_check_took_for_silent_stays_while_the_player_hears_sound() {
    let mut open = open_of(&["playlist"]);
    open.links[0].1 = working(Some(SourceFlaw::NoSound));
    let rig = Rig::playing("flaw_heard", open.clone());
    rig.sees(PlaybackState::Playing, 5_000, 45 * MINUTE);
    open.links.push((link("late", 720), working(None)));
    show_open_update(&rig.bridge.ctx, &rig.bridge.ui, open);
    assert_eq!(rig.names(), ["playlist"]);
    assert_eq!(rig.told(), "");
}

/// A video of this kind may be short, and stays although another source works.
fn assert_only_told(label: &str, kind: PlaybackKind) {
    let rig = Rig::playing_kind(label, open_of(&["a", "b"]), kind);
    rig.sees(PlaybackState::Playing, 1_000, 30_000);
    assert_eq!(rig.told(), "", "a short one is fine");
    rig.is_silent_at(3_000);
    assert_eq!(rig.names(), ["a"]);
    assert_eq!(rig.told(), "This source has no sound");
}

#[test]
fn a_silent_trailer_is_told_about_and_never_changed_or_judged_by_length() {
    assert_only_told("flaw_trailer", PlaybackKind::Trailer);
}

#[test]
fn a_silent_channel_is_told_about_and_never_changed_or_judged_by_length() {
    assert_only_told("flaw_channel", PlaybackKind::LiveChannel);
}

#[test]
fn a_new_video_starts_with_a_clean_slate() {
    let rig = Rig::playing("flaw_reset", open_of(&["a", "b", "c", "d"]));
    rig.is_silent_at(3_000);
    rig.is_silent_at(3_000);
    let mut session = rig.bridge.ctx.session.borrow_mut();
    assert!(session.sources_seen().links[0].1 != working(None));
    session.reset_for_new_open();
    session.flaws.found(true, None);
    assert!(session.flaws.may_leave_for(None), "two changes again");
    assert_eq!(session.sources_seen().links[3].1, working(None));
}

#[test]
fn expected_length_comes_from_the_title_page_the_video_was_opened_from() {
    let bridge = TestBridge::new("flaw_expected");
    let mut session = bridge.ctx.session.borrow_mut();
    session.details.url = "https://samplecine.test/show".to_owned();
    session.details.media_type = "TvSeries".to_owned();
    session.details.extras.run_time_minutes = Some(300);
    session.episodes = vec![EpisodeRow {
        data: EPISODE.to_owned(),
        run_time_minutes: Some(45),
        ..EpisodeRow::default()
    }];
    let episode = item(PlaybackKind::Title);
    let of = |item: &PlaybackItem, data: &str| expected_length_of(&session, item, data);
    let known = ExpectedLength::of_title("TvSeries", true, Some(45));
    assert_eq!(of(&episode, EPISODE), known);
    let unknown = ExpectedLength::of_title("TvSeries", true, None);
    assert_eq!(of(&episode, "another"), unknown, "not the show's 300");
    let film = PlaybackItem {
        season: None,
        episode: None,
        ..episode.clone()
    };
    let as_film = ExpectedLength::of_title("TvSeries", false, Some(300));
    assert_eq!(of(&film, "film"), as_film);
    let elsewhere = PlaybackItem {
        detail_url: "https://samplecine.test/other".to_owned(),
        ..episode
    };
    assert_eq!(of(&elsewhere, EPISODE), ExpectedLength::Any);
    for kind in [PlaybackKind::Trailer, PlaybackKind::LiveChannel] {
        assert_eq!(of(&item(kind), EPISODE), ExpectedLength::Any);
    }
}
