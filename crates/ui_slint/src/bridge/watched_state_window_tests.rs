//! Coming back from the player to a title page, on a real (headless) window with the real
//! services and database: the page shows what is stored now, and only that changed on it.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use app_services::{PlaybackItem, PlaybackKind, StreamSelection};
use core_model::{DubStatus, EpisodeInfo, LoadDetails, PlayableLink};
use player_api::{
    PlaybackRequest, PlaybackState, PlaybackStatus, PlayerError, Seeking, VideoPlayer,
};
use slint::{ComponentHandle, Image, Model, Rgb8Pixel, SharedPixelBuffer};

use super::*;
use crate::bridge::catalog_events::show_details;
use crate::bridge::details_callbacks::{episode_item, EpisodePlaybackContext};
use crate::bridge::details_lifecycle::{prepare_details_load, teardown_details};
use crate::bridge::details_page::details_page;
use crate::bridge::event_dispatch::{apply_event_for_tests, drain_events};
use crate::bridge::focus_screens::FocusScreen;
use crate::bridge::layer_lifecycle::on_layer4_enter;
use crate::bridge::player_exit::exit_player;
use crate::bridge::test_bridge::TestBridge;
use crate::focus_grid::FocusPoint;
use crate::DubChoice;

const MINUTE: i64 = 60_000;
const FILM: &str = "https://p.test/film";
const SHOW: &str = "https://p.test/show";

/// A player whose place in the video the test sets.
#[derive(Default)]
struct PlacedPlayer(Mutex<PlaybackStatus>);

impl PlacedPlayer {
    fn is_at(&self, state: PlaybackState, position_ms: i64, duration_ms: i64) {
        *self.0.lock().expect("status") = PlaybackStatus {
            state,
            position_ms,
            duration_ms,
            ..PlaybackStatus::default()
        };
    }
}

impl VideoPlayer for PlacedPlayer {
    fn play(&self, _: &PlaybackRequest) -> Result<(), PlayerError> {
        self.is_at(PlaybackState::Loading, 0, 0);
        Ok(())
    }
    fn set_paused(&self, _: bool) -> Result<(), PlayerError> {
        Ok(())
    }
    fn seek_to(&self, _: i64) -> Result<(), PlayerError> {
        Ok(())
    }
    fn stop(&self) -> Result<(), PlayerError> {
        self.is_at(PlaybackState::Idle, 0, 0);
        Ok(())
    }
    fn status(&self) -> PlaybackStatus {
        self.0.lock().expect("status").clone()
    }
}

struct Rig {
    bridge: TestBridge,
    player: Arc<PlacedPlayer>,
}

impl Rig {
    fn new(label: &str) -> Self {
        let player = Arc::new(PlacedPlayer::default());
        let bridge = TestBridge::with_player(label, Arc::clone(&player) as Arc<dyn VideoPlayer>);
        bridge.ui.set_starting(false);
        Self { bridge, player }
    }

    fn open(&self, details: LoadDetails) {
        let ctx = &self.bridge.ctx;
        let target = DetailsTarget {
            provider: "SampleCine".to_owned(),
            url: details.url.clone(),
            data: details.url.clone(),
            media_key: details.url.clone(),
            ..DetailsTarget::default()
        };
        prepare_details_load(ctx, target.clone());
        let page = details_page(&ctx.services, target, details, String::new());
        show_details(ctx, &self.bridge.ui, page);
    }

    fn film_item(&self, kind: PlaybackKind) -> PlaybackItem {
        PlaybackItem {
            provider: "SampleCine".to_owned(),
            media_key: FILM.to_owned(),
            title: "Sample Film".to_owned(),
            detail_url: FILM.to_owned(),
            poster_url: None,
            season: None,
            episode: None,
            next_episode: None,
            kind,
        }
    }

    /// Episode `index` of the group the page shows.
    fn episode(&self, index: usize) -> PlaybackItem {
        let session = self.bridge.ctx.session.borrow();
        let context = EpisodePlaybackContext {
            details: &session.details,
            show_title: "Sample Show",
            now_ms: 0,
        };
        episode_item(&context, &session.episodes, index).expect("the episode")
    }

    /// Opens the player with `item` and lets it play to `minute` of 100.
    fn watch(&self, item: PlaybackItem, minute: i64) {
        let (ctx, ui) = (&self.bridge.ctx, &self.bridge.ui);
        let link = PlayableLink {
            url: "https://v.test/video.mkv".to_owned(),
            ..PlayableLink::default()
        };
        let stream = StreamSelection {
            link: &link,
            subtitles: &[],
            start_position_ms: 0,
            seeking: Seeking::Anywhere,
            expected_length: app_services::ExpectedLength::Any,
            is_reopened: false,
        };
        let playback = ctx.services.playback.as_ref().expect("player");
        ctx.session.borrow_mut().target = Some(item.clone());
        playback.start_at(item, &stream).expect("plays");
        if !ui.get_player_open() {
            ui.set_player_open(true);
            on_layer4_enter(ctx, ui);
        }
        let state = if minute == 100 {
            PlaybackState::Ended
        } else {
            PlaybackState::Playing
        };
        self.player.is_at(state, minute * MINUTE, 100 * MINUTE);
        playback.tick();
    }

    fn leave(&self) {
        exit_player(&self.bridge.ctx, &self.bridge.ui, None);
    }

    fn label(&self) -> String {
        self.bridge.ui.get_resume_label().to_string()
    }

    /// Shows background results until the main button says `label`.
    fn wait_for_label(&self, label: &str) {
        let deadline = Instant::now() + Duration::from_secs(5);
        while self.label() != label {
            assert!(
                Instant::now() < deadline,
                "it says {:?}, not {label:?}",
                self.label()
            );
            std::thread::sleep(Duration::from_millis(2));
            drain_events(&self.bridge.ctx, &self.bridge.ui);
        }
    }

    /// `(share watched in percent, watched)` of the cards on screen.
    fn marks(&self) -> Vec<(i32, bool)> {
        let cards = self.bridge.ui.get_episodes();
        cards
            .iter()
            .map(|card| ((card.progress * 100.0).round() as i32, card.watched))
            .collect()
    }

    fn focus(&self, col: i32) {
        let mut session = self.bridge.ctx.session.borrow_mut();
        let grid = session.focus.entry(FocusScreen::Details).or_default();
        grid.set(FocusPoint { row: 0, col });
    }

    fn focused_col(&self) -> i32 {
        self.bridge.ui.get_focus_col()
    }
}

fn film() -> LoadDetails {
    LoadDetails {
        name: "Sample Film".to_owned(),
        url: FILM.to_owned(),
        ..LoadDetails::default()
    }
}

fn show() -> LoadDetails {
    let group = |dub: DubStatus| {
        (1..=2).flat_map(move |season| {
            (1..=25).map(move |number| EpisodeInfo {
                data: format!("{dub:?}-{season}-{number}"),
                season: Some(season),
                episode: Some(number),
                dub,
                ..EpisodeInfo::default()
            })
        })
    };
    LoadDetails {
        name: "Sample Show".to_owned(),
        url: SHOW.to_owned(),
        episodes: group(DubStatus::Subbed)
            .chain(group(DubStatus::Dubbed))
            .collect(),
        ..LoadDetails::default()
    }
}

/// A 1x1 picture, as a loaded still.
fn picture() -> Image {
    Image::from_rgb8(SharedPixelBuffer::<Rgb8Pixel>::clone_from_slice(
        &[1, 2, 3],
        1,
        1,
    ))
}

#[test]
fn a_film_left_in_the_middle_can_be_resumed_from_its_page() {
    let rig = Rig::new("resume_film");
    rig.open(film());
    assert_eq!(rig.label(), "");
    rig.watch(rig.film_item(PlaybackKind::Title), 32);
    rig.leave();
    rig.wait_for_label("Resume (1h 8m left)");
    assert_eq!(rig.bridge.ui.get_details_resume_key(), FILM);
    assert!(!rig.bridge.ui.get_show_secondary_play());
    let session = rig.bridge.ctx.session.borrow();
    assert_eq!(session.details.resume_media_key.as_deref(), Some(FILM));
}

#[test]
fn a_film_watched_to_the_end_starts_anew_from_its_page() {
    let rig = Rig::new("resume_film_done");
    rig.open(film());
    rig.watch(rig.film_item(PlaybackKind::Title), 32);
    rig.leave();
    rig.wait_for_label("Resume (1h 8m left)");
    rig.watch(rig.film_item(PlaybackKind::Title), 100);
    rig.leave();
    rig.wait_for_label("");
    assert_eq!(rig.bridge.ui.get_details_resume_key(), "");
    let session = rig.bridge.ctx.session.borrow();
    assert!(session.details.resume_target.is_none());
}

#[test]
fn a_show_follows_the_episodes_watched_in_the_player() {
    let rig = Rig::new("resume_show");
    let ui = &rig.bridge.ui;
    rig.open(show());
    let cards = ui.get_episodes();

    // The first episode ends in the player, which goes on with the second.
    rig.watch(rig.episode(0), 100);
    rig.watch(rig.episode(1), 25);
    rig.leave();
    // Its still came back before the answer from the database.
    let mut first = cards.row_data(0).expect("a card");
    first.image = picture();
    cards.set_row_data(0, first);

    rig.wait_for_label("Resume S1 E2 (1h 15m left)");
    assert_eq!(ui.get_details_resume_key(), "Subbed-1-2");
    assert_eq!(ui.get_play_label(), "Play S1 E1");
    assert!(ui.get_show_secondary_play());
    assert_eq!(rig.marks()[..3], [(100, true), (25, false), (0, false)]);
    assert!(ui.get_episodes() == cards, "the same cards");
    assert!(cards.row_data(0).expect("a card").image.size().width > 0);

    // Watched to the end: the page goes on with the episode after it.
    rig.watch(rig.episode(1), 100);
    rig.leave();
    rig.wait_for_label("Resume S1 E3");
    assert_eq!(rig.marks()[..3], [(100, true), (100, true), (0, false)]);
}

/// The viewer looks at the dubbed second season, newest first, its second range, scrolled down.
#[test]
fn everything_else_on_the_page_stays_as_the_viewer_left_it() {
    let rig = Rig::new("resume_keeps_view");
    let (ctx, ui) = (&rig.bridge.ctx, &rig.bridge.ui);
    rig.open(show());
    crate::bridge::dub_picker::switch_to_dub(ctx, DubStatus::Dubbed);
    ui.set_season_filter(2);
    {
        let mut session = ctx.session.borrow_mut();
        session.details.episodes_descending = true;
        session.details.episode_chunk = 1;
    }
    crate::bridge::details_view::show_episode_list(ctx, ui);
    ui.set_details_scroll_y(-300.0);
    let view = || {
        let session = ctx.session.borrow();
        (
            (ui.get_season_filter(), ui.get_episode_active_range()),
            ui.get_episodes_ascending(),
            session.details.dub,
            ui.global::<DubChoice>().get_active(),
            ui.get_details_scroll_y(),
            ui.get_episodes()
                .iter()
                .map(|card| card.data.to_string())
                .collect::<Vec<_>>(),
        )
    };
    let before = view();
    assert_eq!(before.5.first().map(String::as_str), Some("Dubbed-2-5"));

    rig.watch(rig.episode(25 + 2), 60); // season 2, episode 3
    rig.leave();
    rig.wait_for_label("Resume S2 E3 (40m left)");
    assert_eq!(view(), before);
    assert_eq!(rig.marks()[2], (60, false), "the third card is episode 3");
}

#[test]
fn the_focus_stays_on_its_button_when_resume_joins_play() {
    let rig = Rig::new("resume_focus");
    rig.open(show());
    rig.focus(1); // Save to Library
    rig.watch(rig.episode(3), 50);
    rig.leave();
    rig.wait_for_label("Resume S1 E4 (50m left)");
    assert_eq!(rig.focused_col(), 2, "Resume, Play, then Save to Library");

    rig.focus(1); // the second Play
    rig.watch(rig.episode(0), 50);
    rig.leave();
    rig.wait_for_label("Resume S1 E1 (50m left)");
    assert_eq!(rig.focused_col(), 0, "Resume plays that same episode now");
}

#[test]
fn leaving_a_trailer_reads_and_changes_nothing() {
    let rig = Rig::new("resume_trailer");
    let (ctx, ui) = (&rig.bridge.ctx, &rig.bridge.ui);
    rig.open(film());
    ui.set_resume_label("Resume (5m left)".into());
    let earlier = ctx.issue_ticket(RequestKind::WatchedState);
    rig.watch(rig.film_item(PlaybackKind::Trailer), 1);
    rig.leave();
    assert!(
        ctx.session.borrow().tickets.is_current(earlier),
        "nothing was asked for"
    );
    assert_eq!(rig.label(), "Resume (5m left)");
    let library = &ctx.services.library;
    assert!(library
        .resume_pointer("SampleCine", FILM)
        .expect("read")
        .is_none());
}

/// Deterministic interleaving: the answer for the film arrives when another page is open, or none.
#[test]
fn an_answer_for_another_page_is_dropped() {
    let rig = Rig::new("resume_late");
    let (ctx, ui) = (&rig.bridge.ctx, &rig.bridge.ui);
    let late_answer = || {
        let ticket = ctx.issue_ticket(RequestKind::WatchedState);
        let resume = ResumePlace {
            label: "Resume (1h 8m left)".to_owned(),
            media_key: Some(FILM.to_owned()),
            target: None,
        };
        let state = WatchedState {
            episodes: Vec::new(),
            resume,
        };
        UiEvent::WatchedStateRead(ticket, Box::new(state))
    };
    rig.open(film());
    let answer = late_answer();
    rig.open(show());
    let cards = ui.get_episodes().row_count();
    apply_event_for_tests(ctx, ui, answer);
    assert_eq!(rig.label(), "");
    assert_eq!(ui.get_episodes().row_count(), cards);
    assert_eq!(ctx.session.borrow().all_episodes.len(), 100);

    let answer = late_answer();
    teardown_details(ctx, ui);
    apply_event_for_tests(ctx, ui, answer);
    assert_eq!(rig.label(), "");
}

/// Many short visits to the player, one after the other: the workers' answers come in any order
/// and the page ends on the last place.
#[test]
fn after_many_visits_to_the_player_the_last_place_counts() {
    let rig = Rig::new("resume_burst");
    rig.open(film());
    for minute in 1..=40 {
        rig.watch(rig.film_item(PlaybackKind::Title), minute);
        rig.leave();
        if minute % 7 == 0 {
            drain_events(&rig.bridge.ctx, &rig.bridge.ui);
        }
    }
    rig.wait_for_label("Resume (1h left)");
    // Whatever is still on its way is older and dropped.
    std::thread::sleep(Duration::from_millis(100));
    drain_events(&rig.bridge.ctx, &rig.bridge.ui);
    assert_eq!(rig.label(), "Resume (1h left)");
}
