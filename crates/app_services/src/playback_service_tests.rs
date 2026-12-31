use storage::Database;

use super::*;
use crate::playback_types::{NextEpisode, PlaybackKind};
use crate::test_support::{FakePlayer, FixedClock};

fn setup() -> (
    PlaybackService,
    Arc<FakePlayer>,
    WatchProgressStore,
    ResumeStore,
    Arc<FixedClock>,
) {
    let player = Arc::new(FakePlayer::default());
    let database = Arc::new(Database::open_in_memory().expect("memory db"));
    let progress = WatchProgressStore::new(Arc::clone(&database));
    let resume = ResumeStore::new(Arc::clone(&database));
    let clock = Arc::new(FixedClock::at(1_000));
    let service = PlaybackService::new(
        Arc::clone(&player) as Arc<dyn VideoPlayer>,
        progress.clone(),
        resume.clone(),
        Arc::clone(&clock) as Arc<dyn Clock>,
    );
    (service, player, progress, resume, clock)
}

/// A round of the player timer, with the disk having taken what it handed over.
fn tick(service: &PlaybackService) {
    let _ = service.tick();
    service.flush_progress();
}

fn item() -> PlaybackItem {
    PlaybackItem {
        provider: "P".into(),
        media_key: "ep1".into(),
        title: "Episode 1".into(),
        detail_url: "https://show/1".into(),
        poster_url: Some("p.png".into()),
        season: Some(1),
        episode: Some(1),
        next_episode: Some(NextEpisode {
            media_key: "ep2".into(),
            season: Some(1),
            episode: Some(2),
        }),
        kind: PlaybackKind::Title,
    }
}

fn link() -> PlayableLink {
    PlayableLink {
        url: "https://cdn.test/v.mp4".into(),
        referer: "https://site.test".into(),
        ..PlayableLink::default()
    }
}

fn status(state: PlaybackState, position_ms: i64) -> PlaybackStatus {
    PlaybackStatus {
        state,
        position_ms,
        duration_ms: 100_000,
        has_video: true,
        ..PlaybackStatus::default()
    }
}

#[test]
fn boundary_test_89_90_91_percent() {
    assert!(!is_over_watch_threshold(89_000, 100_000));
    assert!(is_over_watch_threshold(90_000, 100_000));
    assert!(is_over_watch_threshold(91_000, 100_000));
}

#[test]
fn start_sends_url_referer_and_subtitles_to_the_player() {
    let (service, player, _, _, _) = setup();
    let subtitle = SubtitleTrack {
        lang: "English".into(),
        url: "https://s.test/en.vtt".into(),
        headers: None,
    };
    service.start(item(), &link(), &[subtitle]).expect("starts");
    let request = player.requests.lock().expect("lock")[0].clone();
    assert_eq!(request.url, "https://cdn.test/v.mp4");
    assert_eq!(request.referer, "https://site.test");
    assert_eq!(request.subtitles[0].language, "English");
}

#[test]
fn progress_is_saved_only_after_it_moved_enough() {
    let (service, player, progress, _, clock) = setup();
    service.start(item(), &link(), &[]).expect("starts");
    player.report(status(PlaybackState::Playing, 2_000));
    tick(&service);
    assert!(
        progress.get("P", "ep1").expect("get").is_none(),
        "2s is below the save threshold"
    );
    clock.set(7_000);
    player.report(status(PlaybackState::Playing, 6_000));
    tick(&service);
    assert_eq!(
        progress
            .get("P", "ep1")
            .expect("get")
            .expect("saved")
            .position_ms,
        6_000
    );
}

#[test]
fn under_90_percent_keeps_current_episode_as_resume_pointer() {
    let (service, player, _, resume, clock) = setup();
    service.start(item(), &link(), &[]).expect("starts");
    clock.set(10_000);
    player.report(status(PlaybackState::Playing, 89_000));
    tick(&service);

    let pointer = resume
        .get("P", "https://show/1")
        .expect("get")
        .expect("present");
    assert_eq!(pointer.media_key, "ep1");
    assert_eq!(pointer.season, Some(1));
    assert_eq!(pointer.episode, Some(1));
}

#[test]
fn at_or_over_90_percent_advances_to_next_episode() {
    let (service, player, _, resume, clock) = setup();
    service.start(item(), &link(), &[]).expect("starts");
    clock.set(10_000);
    player.report(status(PlaybackState::Playing, 90_000));
    tick(&service);

    let pointer = resume
        .get("P", "https://show/1")
        .expect("get")
        .expect("present");
    assert_eq!(pointer.media_key, "ep2");
    assert_eq!(pointer.season, Some(1));
    assert_eq!(pointer.episode, Some(2));
}

#[test]
fn movie_or_last_episode_at_90_percent_removes_resume_pointer() {
    let (service, player, _, resume, clock) = setup();
    let mut last_ep = item();
    last_ep.next_episode = None;
    service.start(last_ep, &link(), &[]).expect("starts");

    clock.set(5_000);
    player.report(status(PlaybackState::Playing, 50_000));
    tick(&service);
    assert!(resume.get("P", "https://show/1").expect("get").is_some());

    clock.set(10_000);
    player.report(status(PlaybackState::Playing, 91_000));
    tick(&service);
    assert!(
        resume.get("P", "https://show/1").expect("get").is_none(),
        "finished show without next episode leaves continue watching"
    );
}

#[test]
fn start_at_uses_the_given_position_instead_of_the_saved_one() {
    let (service, player, _, _, _) = setup();
    let stream = StreamSelection {
        link: &link(),
        subtitles: &[],
        start_position_ms: 77_000,
        seeking: player_api::Seeking::Anywhere,
        expected_length: crate::ExpectedLength::Any,
        is_reopened: false,
    };
    service.start_at(item(), &stream).expect("starts");
    assert_eq!(
        player.requests.lock().expect("lock")[0].start_position_ms,
        77_000
    );
}

#[test]
fn start_at_hands_the_player_how_far_it_may_jump() {
    let (service, player, _, _, _) = setup();
    let stream = StreamSelection {
        link: &link(),
        subtitles: &[],
        start_position_ms: 0,
        seeking: player_api::Seeking::WithinDownloaded,
        expected_length: crate::ExpectedLength::Any,
        is_reopened: false,
    };
    service.start_at(item(), &stream).expect("starts");
    assert_eq!(
        player.requests.lock().expect("lock")[0].seeking,
        player_api::Seeking::WithinDownloaded
    );
}

#[test]
fn restarting_resumes_from_the_saved_position() {
    let (service, player, _, _, _) = setup();
    service.start(item(), &link(), &[]).expect("starts");
    player.report(status(PlaybackState::Playing, 42_000));
    tick(&service);
    service.start(item(), &link(), &[]).expect("starts again");
    assert_eq!(
        player.requests.lock().expect("lock")[1].start_position_ms,
        42_000
    );
}

#[test]
fn finished_items_restart_from_the_beginning() {
    let (service, player, _, _, _) = setup();
    service.start(item(), &link(), &[]).expect("starts");
    player.report(status(PlaybackState::Ended, 100_000));
    tick(&service);
    assert_eq!(service.resume_position_ms(&item()).expect("resume"), 0);
}

#[test]
fn the_players_detailed_log_follows_the_debug_switch_both_ways() {
    let (service, player, ..) = setup();
    assert!(!player.verbose_log.load(std::sync::atomic::Ordering::SeqCst));
    service.set_verbose_player_log(true);
    assert!(player.verbose_log.load(std::sync::atomic::Ordering::SeqCst));
    service.set_verbose_player_log(false);
    assert!(!player.verbose_log.load(std::sync::atomic::Ordering::SeqCst));
}

#[test]
fn set_cache_limits_forwards_to_the_player() {
    let (service, player, ..) = setup();
    service
        .set_cache_limits(player_api::CacheLimits {
            ahead_bytes: 60,
            behind_bytes: 20,
        })
        .expect("limits");
    assert_eq!(*player.calls.lock().expect("lock"), ["cache 60 20"]);
}

#[test]
fn every_control_reaches_the_player_in_order() {
    let (service, player, ..) = setup();
    assert!(
        !service.is_embedded(),
        "a player that draws into a window is not embedded"
    );
    service.set_paused(true).expect("pause");
    service.seek_to(42_000).expect("seek");
    service.set_volume(80).expect("volume");
    service
        .select_track(player_api::TrackKind::Subtitle, Some(3))
        .expect("track");
    service.set_surface_size(1280, 720);
    service.set_preferred_audio(Some(player_api::ENGLISH));
    service.set_preferred_subtitles(&[player_api::ENGLISH]);
    service.add_subtitles(&[SubtitleTrack {
        lang: "Arabic".into(),
        url: "https://s.test/ar.vtt".into(),
        headers: None,
    }]);
    assert_eq!(
        *player.calls.lock().expect("lock"),
        [
            "paused true",
            "seek 42000",
            "volume 80",
            "track Subtitle Some(3)",
            "surface 1280x720",
            "audio Some(\"English\")",
            "subtitles [\"English\"]",
            "subtitle Arabic https://s.test/ar.vtt",
        ]
    );
}

#[test]
fn a_control_the_player_refuses_is_reported_to_the_caller() {
    let (service, player, ..) = setup();
    *player.failing.lock().expect("lock") = Some("not loaded".into());
    let answers = [
        ("seek", service.seek_to(1)),
        ("pause", service.set_paused(false)),
        ("volume", service.set_volume(1)),
        (
            "track",
            service.select_track(player_api::TrackKind::Audio, None),
        ),
        ("stop", service.stop()),
    ];
    for (control, answer) in answers {
        assert!(
            matches!(answer, Err(ServiceError::Player(_))),
            "{control}: {answer:?}"
        );
    }
}

#[test]
fn stopping_saves_where_the_viewer_stopped_and_forgets_the_stream() {
    let (service, player, progress, _, clock) = setup();
    service.start(item(), &link(), &[]).expect("starts");
    // Below the save interval: only the stop itself can have saved it.
    player.report(status(PlaybackState::Playing, 3_000));
    service.stop().expect("stops");
    let saved = |progress: &WatchProgressStore| {
        progress
            .get("P", "ep1")
            .expect("get")
            .expect("saved")
            .position_ms
    };
    assert_eq!(saved(&progress), 3_000);
    assert_eq!(
        player
            .calls
            .lock()
            .expect("lock")
            .last()
            .map(String::as_str),
        Some("stop")
    );

    clock.set(60_000);
    player.report(status(PlaybackState::Playing, 50_000));
    tick(&service);
    assert_eq!(
        saved(&progress),
        3_000,
        "a stopped stream is not saved again"
    );
}

/// A GL target that has nothing to draw.
struct NoPicture;

impl player_api::GlVideoTarget for NoPicture {
    fn attach(&self, _loader: player_api::GlLoader<'_>) -> Result<(), player_api::PlayerError> {
        Ok(())
    }
    fn frame_pending(&self) -> bool {
        false
    }
    fn render(
        &self,
        _width: u32,
        _height: u32,
    ) -> Result<Option<player_api::GlPicture>, player_api::PlayerError> {
        Ok(None)
    }
    fn detach(&self) {}
}

#[test]
fn the_players_answers_are_passed_through() {
    let (service, player, ..) = setup();
    let frame = Arc::new(player_api::VideoFrame {
        width: 2,
        height: 1,
        rgba: vec![0; 8],
        serial: 4,
    });
    *player.answers.lock().expect("lock") = crate::test_support::PlayerAnswers {
        tracks: vec![player_api::MediaTrack {
            id: 2,
            kind: player_api::TrackKind::Audio,
            language: "eng".into(),
            title: "Main".into(),
            selected: true,
            external: false,
        }],
        chapters: vec![player_api::Chapter {
            title: "Opening".into(),
            time_ms: 0,
        }],
        pending_subtitles: 3,
        embedded: true,
        frame: Some(Arc::clone(&frame)),
        gl_target: Some(Arc::new(NoPicture)),
    };
    player.report(status(PlaybackState::Paused, 9_000));
    assert_eq!(service.status().position_ms, 9_000);
    assert_eq!(service.pending_subtitles(), 3);
    assert_eq!(service.tracks().first().map(|t| t.id), Some(2));
    assert_eq!(
        service.chapters().first().map(|c| c.title.as_str()),
        Some("Opening")
    );
    assert!(service.is_embedded());
    assert_eq!(service.latest_frame(0).map(|f| f.serial), Some(4));
    assert!(
        service.latest_frame(4).is_none(),
        "the frame already drawn is not sent again"
    );
    assert!(service.gl_target().is_some());
}

#[test]
fn resuming_partway_saves_again_only_once_it_moved_enough_from_there() {
    let (service, player, progress, _, clock) = setup();
    let stream = StreamSelection {
        link: &link(),
        subtitles: &[],
        start_position_ms: 30_000,
        seeking: player_api::Seeking::Anywhere,
        expected_length: crate::ExpectedLength::Any,
        is_reopened: false,
    };
    service.start_at(item(), &stream).expect("starts");
    clock.set(2_000);
    player.report(status(PlaybackState::Playing, 31_000));
    tick(&service);
    assert!(
        progress.get("P", "ep1").expect("get").is_none(),
        "one second after the resume point is not worth a save"
    );
    player.report(status(PlaybackState::Playing, 36_000));
    tick(&service);
    assert_eq!(
        progress
            .get("P", "ep1")
            .expect("get")
            .map(|p| p.position_ms),
        Some(36_000)
    );
}

fn live_channel() -> PlaybackItem {
    PlaybackItem {
        media_key: "channel-7".into(),
        title: "Channel 7".into(),
        detail_url: "https://live/7".into(),
        season: None,
        episode: None,
        next_episode: None,
        kind: PlaybackKind::LiveChannel,
        ..item()
    }
}

fn live_status(state: PlaybackState, position_ms: i64) -> PlaybackStatus {
    PlaybackStatus {
        duration_ms: 0,
        ..status(state, position_ms)
    }
}

#[test]
fn live_channel_progress_is_never_saved() {
    let (service, player, progress, resume, clock) = setup();
    service.start(live_channel(), &link(), &[]).expect("starts");
    clock.set(60_000);
    player.report(live_status(PlaybackState::Playing, 60_000));
    tick(&service);
    service.stop().expect("stops");
    assert!(progress.get("P", "channel-7").expect("get").is_none());
    assert!(resume.get("P", "https://live/7").expect("get").is_none());
}

#[test]
fn live_channel_always_starts_at_the_live_edge() {
    let (service, player, progress, _, _) = setup();
    progress
        .save(&WatchProgress {
            provider: "P".into(),
            media_key: "channel-7".into(),
            title: "Channel 7".into(),
            detail_url: "https://live/7".into(),
            position_ms: 42_000,
            ..WatchProgress::default()
        })
        .expect("saved by an older version");
    assert_eq!(
        service.resume_position_ms(&live_channel()).expect("resume"),
        0
    );
    service.start(live_channel(), &link(), &[]).expect("starts");
    assert_eq!(
        player.requests.lock().expect("lock")[0].start_position_ms,
        0
    );
}

#[test]
fn trailer_progress_and_resume_point_are_never_saved() {
    let (service, player, progress, resume, clock) = setup();
    let trailer = PlaybackItem {
        media_key: "trailer:https://video.test/t".into(),
        kind: PlaybackKind::Trailer,
        next_episode: None,
        ..item()
    };
    assert_eq!(service.resume_position_ms(&trailer).expect("reads"), 0);
    service
        .start(trailer.clone(), &link(), &[])
        .expect("starts");
    clock.set(60_000);
    player.report(status(PlaybackState::Playing, 50_000));
    tick(&service);
    service.stop().expect("stops");
    assert!(progress
        .get(&trailer.provider, &trailer.media_key)
        .expect("get")
        .is_none());
    assert!(resume
        .get(&trailer.provider, &trailer.detail_url)
        .expect("get")
        .is_none());
}

#[test]
fn playback_kind_only_a_title_keeps_progress() {
    assert!(PlaybackKind::Title.keeps_progress());
    assert!(!PlaybackKind::LiveChannel.keeps_progress());
    assert!(!PlaybackKind::Trailer.keeps_progress());
    assert!(PlaybackKind::LiveChannel.is_live() && !PlaybackKind::Trailer.is_live());
}

/// The viewer left the episode at 40 minutes; now a source of the wrong length plays from there.
fn playing_from_forty_minutes(
    expected_length: crate::ExpectedLength,
) -> (
    PlaybackService,
    Arc<FakePlayer>,
    WatchProgressStore,
    ResumeStore,
) {
    let (service, player, progress, resume, clock) = setup();
    let before = |position_ms| PlaybackStatus {
        duration_ms: 45 * MINUTE,
        ..status(PlaybackState::Playing, position_ms)
    };
    service.start(item(), &link(), &[]).expect("starts");
    player.report(before(40 * MINUTE));
    tick(&service);
    clock.set(50_000);
    let stream = StreamSelection {
        link: &link(),
        subtitles: &[],
        start_position_ms: 40 * MINUTE,
        seeking: Seeking::Anywhere,
        expected_length,
        is_reopened: false,
    };
    service.start_at(item(), &stream).expect("starts");
    (service, player, progress, resume)
}

const MINUTE: i64 = 60_000;

/// The connection was lost: mpv says the film ended, and stays there while it is reopened.
#[test]
fn an_interrupted_stream_keeps_its_place_and_writes_it_once() {
    let (service, player, progress, resume) = playing_from_forty_minutes(an_episode());
    let broke_off = PlaybackStatus {
        duration_ms: 45 * MINUTE,
        is_length_known: true,
        ..status(PlaybackState::Ended, 30 * MINUTE)
    };
    player.report(broke_off);
    tick(&service);
    let kept = (30 * MINUTE, "ep1".to_owned());
    assert_eq!(place(&progress, &resume), kept);
    // Nothing is written again while it stays there.
    progress.remove("P", "ep1").expect("removes");
    tick(&service);
    assert_eq!(progress.get("P", "ep1").expect("get"), None);
}

#[test]
fn start_at_tells_the_player_that_a_stream_is_opened_once_more() {
    let (service, player, ..) = setup();
    for is_reopened in [false, true] {
        let stream = StreamSelection {
            link: &link(),
            subtitles: &[],
            start_position_ms: 7_000,
            seeking: Seeking::Anywhere,
            expected_length: crate::ExpectedLength::Any,
            is_reopened,
        };
        service.start_at(item(), &stream).expect("starts");
        let requests = player.requests.lock().expect("lock");
        assert_eq!(requests.last().map(|r| r.is_reopened), Some(is_reopened));
    }
}

fn an_episode() -> crate::ExpectedLength {
    crate::ExpectedLength::of_title("TvSeries", true, None)
}

/// Where the viewer left the episode, and the episode the show goes on with.
fn place(progress: &WatchProgressStore, resume: &ResumeStore) -> (i64, String) {
    let saved = progress.get("P", "ep1").expect("get").expect("saved");
    let next = resume.get("P", "https://show/1").expect("get");
    (saved.position_ms, next.expect("pointer").media_key)
}

#[test]
fn a_video_far_too_short_never_counts_as_watched_and_keeps_the_resume_point() {
    let notice = |state, position_ms| PlaybackStatus {
        duration_ms: 22_000,
        is_length_known: true,
        ..status(state, position_ms)
    };
    let (service, player, progress, resume) = playing_from_forty_minutes(an_episode());
    for reported in [
        notice(PlaybackState::Playing, 6_000),
        notice(PlaybackState::Playing, 21_500),
        notice(PlaybackState::Ended, 22_000),
    ] {
        player.report(reported);
        tick(&service);
        let kept = (40 * MINUTE, "ep1".to_owned());
        assert_eq!(place(&progress, &resume), kept);
    }
    service.stop().expect("stops");
    assert_eq!(
        place(&progress, &resume),
        (40 * MINUTE, "ep1".to_owned()),
        "leaving the player does not count it either"
    );
}

#[test]
fn a_stream_opened_past_its_end_keeps_the_resume_point_even_without_a_length() {
    let (service, player, progress, resume) = playing_from_forty_minutes(an_episode());
    let over = PlaybackStatus {
        state: PlaybackState::Ended,
        ..PlaybackStatus::default()
    };
    player.report(over);
    tick(&service);
    service.stop().expect("stops");
    assert_eq!(place(&progress, &resume), (40 * MINUTE, "ep1".to_owned()));
}

#[test]
fn a_length_that_still_grows_or_is_too_long_counts_as_watching() {
    let growing = PlaybackStatus {
        duration_ms: 30_000,
        ..status(PlaybackState::Playing, 8_000)
    };
    let long = PlaybackStatus {
        duration_ms: 380 * MINUTE,
        is_length_known: true,
        ..status(PlaybackState::Playing, 8_000)
    };
    for reported in [growing, long] {
        let (service, player, progress, resume) = playing_from_forty_minutes(an_episode());
        player.report(reported);
        tick(&service);
        assert_eq!(place(&progress, &resume), (8_000, "ep1".to_owned()));
    }
}

#[test]
fn a_short_video_counts_when_nothing_is_known_about_the_title() {
    let (service, player, progress, resume) =
        playing_from_forty_minutes(crate::ExpectedLength::Any);
    player.report(PlaybackStatus {
        duration_ms: 22_000,
        is_length_known: true,
        ..status(PlaybackState::Ended, 22_000)
    });
    tick(&service);
    assert_eq!(place(&progress, &resume), (22_000, "ep2".to_owned()));
}

/// What the player says between the moment a source is asked for and its first picture, and when
/// it never gets there.
fn never_played() -> [(&'static str, PlaybackStatus); 4] {
    let nothing_yet = |state| PlaybackStatus {
        state,
        ..PlaybackStatus::default()
    };
    [
        ("it loads", nothing_yet(PlaybackState::Loading)),
        (
            "it failed before it played",
            nothing_yet(PlaybackState::Failed("mpv error -13".into())),
        ),
        (
            "it is loaded, and the jump to the saved place is on its way",
            PlaybackStatus {
                duration_ms: 45 * MINUTE,
                is_length_known: true,
                ..status(PlaybackState::Playing, 0)
            },
        ),
        (
            "it ended without a picture",
            PlaybackStatus {
                duration_ms: 35 * MINUTE,
                is_length_known: true,
                ..status(PlaybackState::Ended, 0)
            },
        ),
    ]
}

#[test]
fn leaving_before_a_source_really_played_keeps_the_saved_place() {
    for (when, reported) in never_played() {
        // The source took the place of one that played to 40 minutes.
        let (service, player, progress, resume) = playing_from_forty_minutes(an_episode());
        player.report(reported);
        let kept = (40 * MINUTE, "ep1".to_owned());
        tick(&service);
        assert_eq!(place(&progress, &resume), kept, "while {when}");
        service.stop().expect("stops");
        assert_eq!(place(&progress, &resume), kept, "left while {when}");
    }
}

#[test]
fn leaving_a_title_that_never_played_leaves_nothing_to_go_on_with() {
    for (when, reported) in never_played() {
        let (service, player, progress, resume, _) = setup();
        service.start(item(), &link(), &[]).expect("starts");
        player.report(reported);
        tick(&service);
        service.stop().expect("stops");
        assert_eq!(progress.get("P", "ep1").expect("get"), None, "{when}");
        let pointer = resume.get("P", "https://show/1").expect("get");
        assert_eq!(pointer, None, "no Continue watching entry: {when}");
    }
}

#[test]
fn a_source_that_really_played_still_moves_the_place() {
    let at = |state, position_ms| PlaybackStatus {
        duration_ms: 45 * MINUTE,
        is_length_known: true,
        ..status(state, position_ms)
    };
    let failed = PlaybackState::Failed("mpv error -13".into());
    let cases = [
        (at(PlaybackState::Playing, 32 * MINUTE), 32 * MINUTE, "ep1"),
        (at(PlaybackState::Paused, 32 * MINUTE), 32 * MINUTE, "ep1"),
        // It broke off in the middle: the viewer was there.
        (at(failed, 32 * MINUTE), 32 * MINUTE, "ep1"),
        (
            at(PlaybackState::Ended, 45 * MINUTE - 80),
            45 * MINUTE,
            "ep2",
        ),
    ];
    for (reported, position_ms, goes_on_with) in cases {
        let (service, player, progress, resume) = playing_from_forty_minutes(an_episode());
        let state = reported.state.clone();
        player.report(reported);
        service.stop().expect("stops");
        let moved = (position_ms, goes_on_with.to_owned());
        assert_eq!(place(&progress, &resume), moved, "{state:?}");
    }
}
