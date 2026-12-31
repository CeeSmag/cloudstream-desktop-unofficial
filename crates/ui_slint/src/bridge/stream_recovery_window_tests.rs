//! A stream that breaks off, on a real (headless) window with the real services, database and
//! background asking, and a player that says what the test wants. The sources' addresses are ports
//! of this PC where nobody listens.

use std::sync::Mutex;
use std::time::Duration;

use app_services::{NextEpisode, PlaybackItem, PlaybackKind};
use core_model::PlayableLink;
use player_api::{PlaybackRequest, PlayerError, VideoPlayer};

use super::*;
use crate::bridge::event_dispatch::{apply_event_for_tests, drain_events};
use crate::bridge::player_callbacks::wire_player;
use crate::bridge::player_exit::exit_player;
use crate::bridge::player_polling::poll_player;
use crate::bridge::stream_opening::switch_source;
use crate::bridge::test_bridge::TestBridge;
use crate::playback_watch::{SourceCheck, MAX_FALLBACKS};
use crate::request_tickets::Ticket;
use crate::ui_events::EpisodeRow;

const MINUTE: i64 = 60_000;
const LENGTH_MS: i64 = 145 * MINUTE;
const PLACE_MS: i64 = 58 * MINUTE;
const FILM: &str = "https://samplecine.test/film";

/// A player that is where the test says, and what it was asked to do.
#[derive(Default)]
struct ScriptedPlayer {
    told: Mutex<PlaybackStatus>,
    asked: Mutex<Vec<PlaybackRequest>>,
    is_paused: Mutex<bool>,
}

impl ScriptedPlayer {
    fn is_at(&self, state: PlaybackState, position_ms: i64) {
        *self.told.lock().expect("told") = PlaybackStatus {
            state,
            position_ms,
            duration_ms: LENGTH_MS,
            is_length_known: true,
            has_video: true,
            ..PlaybackStatus::default()
        };
    }
}

impl VideoPlayer for ScriptedPlayer {
    fn play(&self, request: &PlaybackRequest) -> Result<(), PlayerError> {
        self.asked.lock().expect("asked").push(request.clone());
        *self.told.lock().expect("told") = PlaybackStatus {
            state: PlaybackState::Loading,
            ..PlaybackStatus::default()
        };
        Ok(())
    }
    fn set_paused(&self, paused: bool) -> Result<(), PlayerError> {
        *self.is_paused.lock().expect("paused") = paused;
        Ok(())
    }
    fn seek_to(&self, _: i64) -> Result<(), PlayerError> {
        Ok(())
    }
    fn stop(&self) -> Result<(), PlayerError> {
        *self.told.lock().expect("told") = PlaybackStatus::default();
        Ok(())
    }
    fn status(&self) -> PlaybackStatus {
        self.told.lock().expect("told").clone()
    }
}

struct Rig {
    bridge: TestBridge,
    player: Arc<ScriptedPlayer>,
}

fn link(at: usize) -> PlayableLink {
    PlayableLink {
        source: format!("Source {at}"),
        url: format!("http://127.0.0.1:1/{at}/film.m3u8"),
        link_type: "M3U8".to_owned(),
        ..PlayableLink::default()
    }
}

fn film(kind: PlaybackKind) -> PlaybackItem {
    PlaybackItem {
        provider: "SampleCine".to_owned(),
        media_key: FILM.to_owned(),
        title: "Sample Film".to_owned(),
        detail_url: FILM.to_owned(),
        kind,
        ..PlaybackItem::default()
    }
}

fn episode_of(at: usize) -> PlaybackItem {
    PlaybackItem {
        media_key: format!("ep{at}"),
        episode: i32::try_from(at).ok(),
        next_episode: (at < 3).then(|| NextEpisode {
            media_key: format!("ep{}", at + 1),
            ..NextEpisode::default()
        }),
        ..film(PlaybackKind::Title)
    }
}

impl Rig {
    /// The player shows `item` on the first of `sources` working sources, at [`PLACE_MS`].
    fn playing(label: &str, item: PlaybackItem, sources: usize) -> Self {
        let player = Arc::new(ScriptedPlayer::default());
        let bridge = TestBridge::with_player(label, Arc::clone(&player) as Arc<dyn VideoPlayer>);
        {
            let mut session = bridge.ctx.session.borrow_mut();
            session.links = (0..sources).map(link).collect();
            session.source_checks = vec![SourceCheck::Working; sources];
            session.target = Some(item);
        }
        bridge.ui.set_player_open(true);
        play_stream(&bridge.ctx, 0, StartPlan::At(0), false).expect("plays");
        let rig = Self { bridge, player };
        rig.is_at(PlaybackState::Playing, PLACE_MS);
        rig
    }

    /// The player says this, and the screen looks at it.
    fn is_at(&self, state: PlaybackState, position_ms: i64) {
        self.player.is_at(state, position_ms);
        self.poll();
    }

    fn poll(&self) {
        poll_player(&self.bridge.ctx, &self.bridge.ui);
    }

    fn breaks_off(&self) {
        self.is_at(PlaybackState::Ended, PLACE_MS);
    }

    /// The ticket of an asking that is under way.
    fn ticket(&self) -> Ticket {
        let mut session = self.bridge.ctx.session.borrow_mut();
        session.tickets.issue(RequestKind::AskSources)
    }

    fn hears(&self, ticket: Ticket, answer: SourcesAnswer) {
        let event = UiEvent::SourcesAsked(ticket, answer);
        apply_event_for_tests(&self.bridge.ctx, &self.bridge.ui, event);
    }

    /// The asking comes back with `answer`.
    fn answers(&self, answer: SourcesAnswer) {
        self.hears(self.ticket(), answer);
    }

    /// Lets the pause before the next try, if there is one, pass at once.
    fn waits_for_the_next_try(&self) {
        let mut session = self.bridge.ctx.session.borrow_mut();
        session.interruption.skip_the_pause();
        drop(session);
        self.poll();
    }

    /// `(source, start, reopened)` of everything the player was asked to play.
    fn plays(&self) -> Vec<(usize, i64, bool)> {
        let asked = self.player.asked.lock().expect("asked");
        asked
            .iter()
            .map(|request| {
                let source = request.url.split('/').nth(3).and_then(|at| at.parse().ok());
                let start = request.start_position_ms;
                (source.expect("a source"), start, request.is_reopened)
            })
            .collect()
    }

    /// The card on screen: shown, given up, the place.
    fn card(&self) -> (bool, bool, String) {
        let global = self.bridge.ui.global::<StreamInterruption>();
        let place = global.get_place().to_string();
        (global.get_shown(), global.get_given_up(), place)
    }

    fn target(&self) -> Option<String> {
        let session = self.bridge.ctx.session.borrow();
        session.target.as_ref().map(|item| item.media_key.clone())
    }

    /// Where the library says the title was left, and whether the show goes on with this episode.
    fn stored(&self, item: &PlaybackItem) -> (i64, Option<String>) {
        let ctx = &self.bridge.ctx;
        let playback = ctx.services.playback.as_ref().expect("player");
        let place = playback.resume_position_ms(item).expect("read");
        let library = &ctx.services.library;
        let pointer = library.resume_pointer(&item.provider, &item.detail_url);
        (
            place,
            pointer.expect("read").map(|pointer| pointer.media_key),
        )
    }
}

/// Runs `test` for each case; a window needs a thread of its own.
fn for_each<T: Send>(cases: impl IntoIterator<Item = T>, test: impl Fn(T) + Sync) {
    let test = &test;
    std::thread::scope(|scope| {
        for case in cases {
            scope.spawn(move || test(case));
        }
    });
}

const OFFLINE: SourcesAnswer = SourcesAnswer::NoneWorks;

fn other(at: usize, is_refused: bool) -> SourcesAnswer {
    SourcesAnswer::OtherWorks {
        url: link(at).url,
        is_refused,
    }
}

#[test]
fn a_stream_that_breaks_off_keeps_the_player_open_at_its_place_with_nothing_watched() {
    let rig = Rig::playing("recovery_keeps", episode_of(1), 1);
    rig.breaks_off();
    for _ in 0..5 {
        rig.poll();
    }
    let ui = &rig.bridge.ui;
    assert!(ui.get_player_open());
    assert_eq!(rig.target().as_deref(), Some("ep1"), "no next episode");
    assert_eq!(rig.card(), (true, false, "58:00".to_owned()));
    assert_eq!(ui.get_position_ms() as i64, PLACE_MS);
    assert_eq!(ui.get_duration_ms() as i64, LENGTH_MS);
    assert_eq!(ui.get_player_waiting(), "", "the card says it");
    let kept = (PLACE_MS, Some("ep1".to_owned()));
    assert_eq!(rig.stored(&episode_of(1)), kept);
    rig.bridge.draw();
}

#[test]
fn a_connection_that_is_back_opens_the_same_stream_once_more_and_the_card_goes() {
    let rig = Rig::playing("recovery_back", film(PlaybackKind::Title), 2);
    rig.breaks_off();
    rig.answers(OFFLINE);
    rig.waits_for_the_next_try();
    rig.answers(SourcesAnswer::SameWorks);
    assert_eq!(rig.plays(), [(0, 0, false), (0, PLACE_MS, true)]);
    rig.poll();
    assert!(rig.card().0, "it still opens");
    assert_eq!(rig.bridge.ui.get_position_ms() as i64, PLACE_MS);
    rig.is_at(PlaybackState::Playing, PLACE_MS + 100);
    assert!(!rig.card().0);
    rig.is_at(PlaybackState::Playing, PLACE_MS + 5_000);
    assert!(!rig.bridge.ctx.session.borrow().interruption.is_running());
    rig.is_at(PlaybackState::Ended, LENGTH_MS - 80);
    assert!(!rig.bridge.ui.get_player_open(), "its real end closes it");
}

/// The real asking in the background, of a port of this PC where nobody listens.
#[test]
fn the_sources_are_really_asked_and_nothing_is_played_while_none_answers() {
    let rig = Rig::playing("recovery_asks", film(PlaybackKind::Title), 3);
    rig.breaks_off();
    let given_up_at = Instant::now() + Duration::from_secs(20);
    while rig.bridge.ctx.session.borrow().interruption.is_asking() {
        assert!(Instant::now() < given_up_at, "no answer");
        std::thread::sleep(Duration::from_millis(5));
        drain_events(&rig.bridge.ctx, &rig.bridge.ui);
    }
    rig.poll();
    assert_eq!(rig.plays().len(), 1);
    assert!(rig.card().0);
}

#[test]
fn another_source_plays_at_the_same_place_when_this_one_refuses() {
    let rig = Rig::playing("recovery_other", film(PlaybackKind::Title), 3);
    rig.breaks_off();
    let ctx = &rig.bridge.ctx;
    assert_eq!(pause_while_away(ctx), Some(true), "the viewer pauses");
    rig.answers(other(2, true));
    assert_eq!(rig.plays()[1..], [(2, PLACE_MS, false)]);
    assert!(*rig.player.is_paused.lock().expect("paused"));
    rig.poll();
    assert!(!rig.card().0);
    assert_eq!(ctx.session.borrow().selected, 2);
}

#[test]
fn no_more_sources_are_asked_than_a_fallback_may_try() {
    let rig = Rig::playing("recovery_limit", film(PlaybackKind::Title), 8);
    let ctx = &rig.bridge.ctx;
    for round in 1..=MAX_FALLBACKS as usize {
        rig.is_at(PlaybackState::Ended, PLACE_MS + round as i64 * MINUTE);
        rig.answers(other(round, true));
    }
    assert_eq!(rig.plays().len(), 1 + MAX_FALLBACKS as usize);
    assert_eq!(ctx.session.borrow().watch.fallbacks_left(), 0);
}

#[test]
fn a_file_that_is_cut_short_ends_as_ever_after_three_stops_but_is_not_watched() {
    let cases = [
        ("recovery_cut_film", film(PlaybackKind::Title), None),
        ("recovery_cut_episode", episode_of(1), Some("ep2")),
    ];
    for_each(cases, |(label, item, next)| {
        let key = item.media_key.clone();
        let rig = Rig::playing(label, item.clone(), 1);
        rig.breaks_off();
        for _ in 0..2 {
            assert_eq!(rig.target().as_deref(), Some(key.as_str()));
            rig.waits_for_the_next_try();
            rig.answers(SourcesAnswer::SameWorks);
            rig.breaks_off();
        }
        assert_eq!(rig.target().as_deref(), next);
        assert_eq!(rig.bridge.ui.get_player_open(), next.is_some());
        assert_eq!(rig.plays().len(), 3, "no loop");
        let notice = rig.bridge.ui.get_notice();
        assert!(notice.contains("stops at 58:00"), "{notice}");
        assert_eq!(rig.stored(&item), (PLACE_MS, Some(key)));
    });
}

#[test]
fn a_channel_a_trailer_and_a_stream_of_unknown_length_end_as_ever() {
    let cases = [
        ("recovery_channel", PlaybackKind::LiveChannel),
        ("recovery_trailer", PlaybackKind::Trailer),
    ];
    for_each(cases, |(label, kind)| {
        let rig = Rig::playing(label, film(kind), 2);
        rig.breaks_off();
        assert!(!rig.bridge.ui.get_player_open(), "{kind:?}");
    });
    let rig = Rig::playing("recovery_unknown", film(PlaybackKind::Title), 2);
    *rig.player.told.lock().expect("told") = PlaybackStatus {
        state: PlaybackState::Ended,
        position_ms: PLACE_MS,
        duration_ms: PLACE_MS + 900,
        ..PlaybackStatus::default()
    };
    rig.poll();
    assert!(!rig.bridge.ui.get_player_open());
}

#[test]
fn once_the_app_gave_up_the_player_waits_and_pause_tries_again() {
    let rig = Rig::playing("recovery_gives_up", film(PlaybackKind::Title), 1);
    wire_player(&rig.bridge.ctx, &rig.bridge.ui);
    rig.breaks_off();
    let ctx = &rig.bridge.ctx;
    ctx.session.borrow_mut().interruption.use_up_the_patience();
    rig.answers(OFFLINE);
    rig.poll();
    assert_eq!(rig.card(), (true, true, "58:00".to_owned()));
    rig.bridge.draw();
    assert!(rig.bridge.ui.get_player_open());
    rig.bridge.ui.invoke_toggle_pause();
    assert!(!*rig.player.is_paused.lock().expect("paused"));
    rig.poll();
    assert_eq!(rig.card(), (true, false, "58:00".to_owned()));
    rig.answers(SourcesAnswer::SameWorks);
    assert_eq!(rig.plays().last(), Some(&(0, PLACE_MS, true)));
}

/// Interleaving: the hosts answer just after the viewer left, chose another source or opened
/// another video. The old stream must not play over it.
#[test]
fn an_answer_that_comes_after_the_viewer_moved_on_plays_nothing() {
    type Act = fn(&Rig);
    let acts: [(&str, Act, usize); 3] = [
        (
            "recovery_left",
            |rig| exit_player(&rig.bridge.ctx, &rig.bridge.ui, None),
            1,
        ),
        (
            "recovery_switched",
            |rig| switch_source(&rig.bridge.ctx, 1),
            2,
        ),
        (
            "recovery_next",
            |rig| {
                crate::bridge::stream_opening::begin_open(
                    &rig.bridge.ctx,
                    episode_of(2),
                    "ep2".to_owned(),
                    "Episode 2",
                );
            },
            1,
        ),
    ];
    for_each(acts, |(label, act, plays)| {
        let rig = Rig::playing(label, episode_of(1), 2);
        rig.breaks_off();
        let ticket = rig.ticket();
        act(&rig);
        rig.hears(ticket, SourcesAnswer::SameWorks);
        rig.hears(ticket, other(1, true));
        assert_eq!(rig.plays().len(), plays, "{label}");
        rig.poll();
        assert!(!rig.card().0, "{label}");
        let session = rig.bridge.ctx.session.borrow();
        assert!(session.asking_sources.is_none(), "{label}: still asking");
    });
}

/// Interleaving: the viewer chose another source, and that one broke off too, before the hosts
/// answered about the first. Without the ticket the old answer would count for the new question.
#[test]
fn an_answer_about_the_last_interruption_does_not_count_for_this_one() {
    let rig = Rig::playing("recovery_stale", film(PlaybackKind::Title), 3);
    rig.breaks_off();
    let old = rig.ticket();
    switch_source(&rig.bridge.ctx, 1);
    rig.is_at(PlaybackState::Playing, PLACE_MS + MINUTE);
    rig.is_at(PlaybackState::Ended, PLACE_MS + MINUTE);
    rig.hears(old, other(2, true));
    assert_eq!(rig.plays().len(), 2);
    rig.answers(SourcesAnswer::SameWorks);
    assert_eq!(rig.plays()[2..], [(1, PLACE_MS + MINUTE, true)]);
}

/// An episode that is over opens the next one, once: the player still says "ended" of the old
/// stream while the next one is searched for.
#[test]
fn an_episode_that_is_over_opens_only_the_next_one() {
    let rig = Rig::playing("recovery_autoplay", episode_of(1), 1);
    let episodes = (1..=3).map(|at| EpisodeRow {
        data: format!("ep{at}"),
        episode: Some(at),
        ..EpisodeRow::default()
    });
    rig.bridge.ctx.session.borrow_mut().episodes = episodes.collect();
    rig.is_at(PlaybackState::Ended, LENGTH_MS - 80);
    for _ in 0..5 {
        rig.poll();
    }
    assert_eq!(rig.target().as_deref(), Some("ep2"));
    assert!(rig.bridge.ui.get_player_open());
    // It has no source: the player does not stay open on an episode that is over.
    let ticket = rig.bridge.ctx.session.borrow().open_ticket;
    let failed = UiEvent::OpenFailed(ticket.expect("opening"), "no working streams".to_owned());
    apply_event_for_tests(&rig.bridge.ctx, &rig.bridge.ui, failed);
    assert!(!rig.bridge.ui.get_player_open());
    assert_eq!(rig.bridge.ui.get_notice(), "no working streams");
}

/// The next episode was asked for and given up again while this one still played: its end counts.
#[test]
fn an_opening_that_was_given_up_does_not_hide_the_end_of_the_video_that_plays() {
    let rig = Rig::playing("recovery_given_up", film(PlaybackKind::Title), 1);
    rig.bridge.ctx.session.borrow_mut().is_opening = true;
    rig.is_at(PlaybackState::Ended, LENGTH_MS - 80);
    assert!(rig.bridge.ui.get_player_open(), "another one is on its way");
    rig.bridge.ctx.session.borrow_mut().abandon_open();
    rig.poll();
    assert!(!rig.bridge.ui.get_player_open());
}
