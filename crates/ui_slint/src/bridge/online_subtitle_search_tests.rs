//! The automatic way: when it asks, what it adds, and that nothing of it reaches another video.

use std::sync::atomic::Ordering as AtomicOrdering;

use app_services::{Decoding, LinkHealth, SeekSupport};
use online_subtitles::{Place, TitleId, TitleKind};
use playback_session::{CheckedOpen, MAX_SUBTITLE_DOWNLOADS};
use player_api::{TrackKind, VideoPlayer};
use slint::ComponentHandle;

use super::*;
use crate::bridge::online_subtitle_rig::{language, provided, text_of, OnlineRig, VIDEO_MS};
use crate::bridge::player_exit::exit_player;
use crate::bridge::preference_callbacks::apply_player_language_preferences;
use crate::bridge::smoother_switch::{offer_smoother_source, wire_smoother_switch};
use crate::bridge::start_over_confirm::{pick_source, wire_start_over_confirm};
use crate::bridge::stream_events::{toggle_focus_sources, toggle_focus_subtitles};
use crate::bridge::stream_opening::{build_refresh_job, switch_source};
use crate::{SmootherSource, StartOverConfirm};

/// When the talking ends in a file that suits the rig's film.
const END_S: u32 = (VIDEO_MS / 1000) as u32 - 200;

fn body(line: &str) -> Vec<u8> {
    text_of(line).into_bytes()
}

/// A site with four Arabic files, the best first.
fn with_arabic(rig: &OnlineRig) -> [String; 4] {
    let offer = |release: &str, length_s| {
        rig.site
            .offer("ar", release, length_s, Some(&body(release)))
    };
    let other_source = offer("Sample.Film.2010.1080p.BluRay.x264-ELSE", END_S);
    let other_cut = offer(
        "Sample.Film.2010.Extended.1080p.WEB-DL.x264-LONG",
        END_S + 900,
    );
    let same_group = offer("Sample.Film.2010.1080p.WEB-DL.x264-GROUP", END_S);
    let same_source = offer("Sample.Film.2010.720p.WEBRip.x264-ELSE", END_S);
    [same_group, same_source, other_source, other_cut]
}

fn is_quiet(rig: &OnlineRig) -> bool {
    let shelf = rig.site.shelf();
    shelf.questions.is_empty() && shelf.searches.is_empty()
}

#[test]
fn a_language_the_provider_lacks_is_found_added_and_turned_on() {
    let rig = OnlineRig::new("online_auto", &["ara", "eng"]);
    let [first, second, third, _] = with_arabic(&rig);
    let ticket = rig.open(&rig.item(None));
    rig.start(ticket, &[provided("English", "https://p.test/en.srt")]);
    rig.wait_until("the provider's file", |rig| rig.shown() == "English");
    assert!(is_quiet(&rig), "the provider still searches");

    rig.finish(ticket);
    rig.wait_until("three Arabic files", |rig| rig.online_labels() == 3);
    let menu = rig.menu();
    let expected = [
        ("Off", "", false),
        ("Arabic (online) 1", "AR", true),
        ("Arabic (online) 2", "AR", false),
        ("Arabic (online) 3", "AR", false),
        ("English", "EN", false),
    ];
    let expected = expected.map(|(label, flag, on)| (label.to_owned(), flag.to_owned(), on));
    assert_eq!(menu, expected);
    let shelf = rig.site.shelf();
    assert_eq!(shelf.languages_asked(), ["ar"], "English is there");
    assert_eq!(shelf.downloads, [first, second, third], "the best first");
    assert_eq!(shelf.questions.len(), 1);
    assert_eq!(
        shelf.questions[0].title,
        TitleId::imdb("tt1234567").expect("id")
    );
    drop(shelf);
    rig.settle();
    assert_eq!(rig.site.shelf().questions.len(), 1, "and it is over");
    assert!(!rig.bridge.ui.get_subtitles_loading());
}

#[test]
fn nothing_is_asked_when_every_language_is_there() {
    let rig = OnlineRig::new("online_enough", &["ara", "eng"]);
    with_arabic(&rig);
    rig.player.played().inside_next = vec![MediaTrack {
        id: 1,
        kind: TrackKind::Subtitle,
        language: "ara".to_owned(),
        title: String::new(),
        selected: false,
        external: false,
    }];
    rig.play_film(&[provided("English", "https://p.test/en.srt")]);
    rig.wait_until("the provider's file", |rig| rig.labels().len() == 3);
    rig.settle();
    assert!(is_quiet(&rig), "Arabic is in the video itself");
}

#[test]
fn a_track_that_only_translates_signs_does_not_count() {
    let rig = OnlineRig::new("online_signs", &["ara"]);
    with_arabic(&rig);
    rig.player.played().inside_next = vec![MediaTrack {
        id: 1,
        kind: TrackKind::Subtitle,
        language: "ara".to_owned(),
        title: "Signs & Songs".to_owned(),
        selected: false,
        external: false,
    }];
    rig.play_film(&[]);
    rig.wait_until("Arabic files", |rig| rig.online_labels() == 3);
}

#[test]
fn nothing_is_asked_before_the_video_is_loaded() {
    let rig = OnlineRig::new("online_loading", &["ara"]);
    with_arabic(&rig);
    rig.player.is_loaded.store(false, AtomicOrdering::SeqCst);
    rig.play_film(&[]);
    rig.settle();
    assert!(is_quiet(&rig), "its own tracks are not known yet");
    rig.player.is_loaded.store(true, AtomicOrdering::SeqCst);
    rig.wait_until("Arabic files", |rig| rig.online_labels() == 3);
}

#[test]
fn the_switch_in_settings_keeps_it_from_asking_by_itself() {
    let rig = OnlineRig::new("online_off", &["ara"]);
    with_arabic(&rig);
    let settings = &rig.ctx().services.settings;
    settings.set_find_subtitles_online(false).expect("saved");
    rig.play_film(&[]);
    rig.settle();
    assert!(is_quiet(&rig));
    rig.open_list();
    assert_eq!(
        rig.site.shelf().languages_asked(),
        ["ar"],
        "the button stays"
    );
    assert_eq!(rig.online_labels(), 0, "and adds nothing unasked");
}

#[test]
fn channels_trailers_and_clips_are_never_asked_for() {
    let rig = OnlineRig::new("online_never", &["ara"]);
    with_arabic(&rig);
    for kind in [PlaybackKind::LiveChannel, PlaybackKind::Trailer] {
        let mut item = rig.item(None);
        item.kind = kind;
        let ticket = rig.open(&item);
        rig.start(ticket, &[]);
        rig.finish(ticket);
        rig.settle();
        assert!(is_quiet(&rig), "{kind:?}");
        assert!(!rig.list().get_available(), "{kind:?}");
    }
    rig.show_title("https://p.test/clip", "Others", None);
    rig.play_film(&[]);
    rig.settle();
    assert!(is_quiet(&rig), "a clip's name stays in the app");
}

#[test]
fn without_a_preferred_language_nothing_is_asked() {
    let rig = OnlineRig::new("online_no_language", &[]);
    with_arabic(&rig);
    rig.play_film(&[]);
    rig.settle();
    assert!(is_quiet(&rig));
}

#[test]
fn a_title_that_is_not_sure_is_left_alone() {
    let rig = OnlineRig::new("online_unsure", &["ara"]);
    with_arabic(&rig);
    rig.site.shelf().titles = vec![SiteTitle {
        id: TitleId::tmdb("7").expect("id"),
        name: "Another Film".to_owned(),
        other_names: Vec::new(),
        year: Some(2010),
        kind: TitleKind::Film,
        file_count: 0,
    }];
    rig.show_title("https://p.test/unknown", "Movie", None);
    rig.play_film(&[]);
    rig.wait_until("the search", |rig| !rig.site.shelf().searches.is_empty());
    rig.settle();
    assert_eq!(rig.online_labels(), 0);
    assert_eq!(rig.site.shelf().downloads.len(), 0);
}

#[test]
fn a_provider_file_that_does_not_load_is_replaced() {
    let rig = OnlineRig::new("online_dead", &["ara"]);
    with_arabic(&rig);
    rig.play_film(&[provided("Arabic", "https://dead.test/ar.srt")]);
    rig.wait_until("Arabic files", |rig| rig.online_labels() == 3);
    assert_eq!(rig.shown(), "Arabic (online) 1");
}

#[test]
fn a_provider_file_that_comes_meanwhile_is_enough() {
    let rig = OnlineRig::new("online_late", &["ara"]);
    with_arabic(&rig);
    rig.site.hold_up();
    let ticket = rig.play_film(&[]);
    rig.wait_until("the question", |rig| !rig.site.shelf().questions.is_empty());
    assert!(rig.bridge.ui.get_subtitles_loading());
    assert_eq!(
        rig.bridge.ui.get_subtitles_status().as_str(),
        "Looking for subtitles online…"
    );
    let track = provided("Arabic", "C:/saved/ar.srt");
    let ready = ReadySubtitleEvent {
        remote_url: "https://p.test/ar.srt".to_owned(),
        track,
    };
    rig.ctx()
        .sender()
        .send(UiEvent::SubtitleReady(ticket, ready));
    rig.look();
    rig.site.go_on();
    rig.settle();
    assert_eq!(rig.labels(), ["Off", "Arabic"]);
    assert!(!rig.bridge.ui.get_subtitles_loading());
}

#[test]
fn a_video_with_many_files_keeps_room_for_the_missing_language() {
    let rig = OnlineRig::new("online_budget", &["ara", "eng"]);
    with_arabic(&rig);
    let many: Vec<SubtitleTrack> = (0..60)
        .map(|n| provided("English", &format!("https://p.test/en{n}.srt")))
        .collect();
    rig.play_film(&many);
    rig.wait_until("Arabic files", |rig| rig.online_labels() == 3);
    // Not "loading is over": a file is counted a moment before it is handed over.
    rig.wait_until("every file", |rig| {
        rig.ctx().session.borrow().ready_subtitles.len() >= MAX_SUBTITLE_DOWNLOADS
    });
    rig.settle();
    assert!(!rig.bridge.ui.get_subtitles_loading());
    let session = rig.ctx().session.borrow();
    assert_eq!(session.ready_subtitles.len(), MAX_SUBTITLE_DOWNLOADS);
    let snapshot = session.subtitle_delivery.as_ref().expect("open").snapshot();
    assert_eq!(snapshot.submitted, MAX_SUBTITLE_DOWNLOADS);
    assert_eq!(snapshot.ready, MAX_SUBTITLE_DOWNLOADS);
}

#[test]
fn a_language_added_while_the_video_plays_is_looked_for() {
    let rig = OnlineRig::new("online_add", &["eng"]);
    with_arabic(&rig);
    rig.play_film(&[provided("English", "https://p.test/en.srt")]);
    rig.wait_until("English", |rig| rig.shown() == "English");
    rig.settle();
    assert!(is_quiet(&rig));
    rig.change_languages(&["ara", "eng"]);
    rig.wait_until("Arabic files", |rig| rig.online_labels() == 3);
    assert_eq!(rig.shown(), "Arabic (online) 1", "it is liked better");
    assert_eq!(rig.labels()[1], "Arabic (online) 1", "and comes first");

    // The other way round, removed, and back: nothing is asked again.
    rig.change_languages(&["eng", "ara"]);
    rig.settle();
    assert_eq!(rig.labels()[1], "English");
    rig.change_languages(&["eng"]);
    rig.change_languages(&["eng", "ara"]);
    rig.settle();
    assert_eq!(rig.site.shelf().questions.len(), 1);
    assert_eq!(rig.site.shelf().downloads.len(), 3);
    assert_eq!(rig.online_labels(), 3);
}

#[test]
fn another_source_keeps_the_files_and_asks_nothing_again() {
    let rig = OnlineRig::new("online_switch", &["ara"]);
    with_arabic(&rig);
    rig.play_film(&[]);
    rig.wait_until("Arabic files", |rig| rig.online_labels() == 3);
    switch_source(rig.ctx(), 1);
    rig.settle();
    assert_eq!(rig.player.played().starts, 2);
    assert_eq!(rig.online_labels(), 3);
    assert_eq!(rig.shown(), "Arabic (online) 1");
    assert_eq!(rig.site.shelf().questions.len(), 1);
    assert_eq!(rig.site.shelf().downloads.len(), 3);
}

#[test]
fn another_source_without_the_first_ones_own_track_is_helped() {
    let rig = OnlineRig::new("online_switch_inside", &["ara"]);
    with_arabic(&rig);
    rig.player.played().inside_next = vec![MediaTrack {
        id: 1,
        kind: TrackKind::Subtitle,
        language: "ara".to_owned(),
        title: String::new(),
        selected: false,
        external: false,
    }];
    rig.play_film(&[]);
    rig.settle();
    assert!(is_quiet(&rig));
    switch_source(rig.ctx(), 1);
    rig.wait_until("Arabic files", |rig| rig.online_labels() == 3);
}

#[test]
fn refreshing_the_sources_keeps_what_was_found() {
    let rig = OnlineRig::new("online_refresh", &["ara"]);
    with_arabic(&rig);
    rig.play_film(&[]);
    rig.wait_until("the first file", |rig| rig.online_labels() >= 1);
    let (job, _) = build_refresh_job(rig.ctx());
    rig.bring(job.ticket, &[]);
    rig.finish(job.ticket);
    rig.settle();
    assert_eq!(rig.site.shelf().questions.len(), 1);
    assert!(rig.shown().starts_with("Arabic (online)"));
}

#[test]
fn opening_the_same_title_again_brings_its_files_without_asking() {
    let rig = OnlineRig::new("online_again", &["ara"]);
    with_arabic(&rig);
    rig.play_film(&[]);
    rig.wait_until("Arabic files", |rig| rig.online_labels() == 3);
    exit_player(rig.ctx(), &rig.bridge.ui, None);
    rig.settle();
    rig.play_film(&[]);
    rig.wait_until("Arabic files again", |rig| rig.online_labels() == 3);
    assert_eq!(rig.shown(), "Arabic (online) 1");
    assert_eq!(rig.site.shelf().questions.len(), 1);
    assert_eq!(rig.site.shelf().downloads.len(), 3);
}

#[test]
fn the_next_and_previous_episode_get_their_own_files() {
    let rig = OnlineRig::new("online_episodes", &["ara"]);
    rig.site.offer(
        "ar",
        "Sample.Show.S01E01.1080p.WEB-DL.x264-GROUP",
        END_S,
        Some(&body("one")),
    );
    rig.site.offer(
        "ar",
        "Sample.Show.S01E02.1080p.WEB-DL.x264-GROUP",
        END_S,
        Some(&body("two")),
    );
    rig.show_title("https://p.test/show", "TvSeries", Some("tt7654321"));
    rig.ctx().session.borrow_mut().episodes = vec![Default::default(); 2];
    for episode in [1, 2, 1] {
        let ticket = rig.open(&rig.item(Some(episode)));
        rig.start(ticket, &[]);
        rig.finish(ticket);
        rig.wait_until("its file", |rig| rig.online_labels() == 1);
        let shown = rig.player.shown_subtitle_file().expect("on").url;
        let text = std::fs::read_to_string(shown).expect("saved");
        let line = if episode == 1 { "one" } else { "two" };
        assert!(text.contains(line), "episode {episode}: {text}");
    }
    let shelf = rig.site.shelf();
    let asked: Vec<Place> = shelf.questions.iter().map(|asked| asked.place).collect();
    let place = |episode| Place::Episode {
        season: Some(1),
        episode,
    };
    assert_eq!(asked, [place(1), place(2)], "going back asks nothing again");
    assert_eq!(shelf.downloads.len(), 2);
}

/// The site answers only after the video was left, or after another one was opened.
#[test]
fn an_answer_for_a_video_that_was_left_goes_nowhere() {
    let rig = OnlineRig::new("online_left", &["ara", "fre"]);
    with_arabic(&rig);
    rig.site.hold_up();
    rig.play_film(&[]);
    rig.wait_until("the question", |rig| !rig.site.shelf().questions.is_empty());
    exit_player(rig.ctx(), &rig.bridge.ui, None);
    rig.site.go_on();
    rig.settle();
    let shelf = rig.site.shelf();
    assert_eq!(
        shelf.languages_asked(),
        ["ar"],
        "the second language is not asked for"
    );
    assert!(shelf.downloads.is_empty());
    drop(shelf);
    assert!(rig.ctx().session.borrow().ready_subtitles.is_empty());

    rig.site.hold_up();
    rig.play_film(&[]);
    rig.settle();
    rig.show_title("https://p.test/other", "Movie", None);
    let ticket = rig.open(&rig.item(None));
    rig.site.go_on();
    rig.start(ticket, &[]);
    rig.finish(ticket);
    rig.settle();
    assert_eq!(rig.labels(), ["Off"], "nothing of the first film");
}

/// A file being downloaded when another video opens is not that video's.
#[test]
fn a_download_for_a_video_that_was_left_goes_nowhere() {
    let rig = OnlineRig::new("online_left_download", &["ara"]);
    with_arabic(&rig);
    rig.site.hold_up_downloads();
    rig.play_film(&[]);
    rig.wait_until("a download", |rig| !rig.site.shelf().downloads.is_empty());
    rig.show_title("https://p.test/other", "Movie", None);
    let ticket = rig.open(&rig.item(None));
    rig.site.go_on();
    rig.start(ticket, &[]);
    rig.finish(ticket);
    rig.settle();
    assert_eq!(rig.online_labels(), 0);
    assert!(
        rig.site.shelf().downloads.len() <= 1,
        "the rest is not fetched"
    );
}

/// Stress: videos are opened, switched, refreshed and left as fast as the interface can, while the
/// site and the downloads answer from their threads. Nothing of one ever shows in another.
#[test]
fn rapid_changes_never_mix_up_two_videos() {
    let rig = OnlineRig::new("online_stress", &["ara", "eng"]);
    rig.site.offer(
        "ar",
        "Sample.Show.S01E01.WEB-DL.x264-GROUP",
        END_S,
        Some(&body("one")),
    );
    rig.site.offer(
        "ar",
        "Sample.Show.S01E02.WEB-DL.x264-GROUP",
        END_S,
        Some(&body("two")),
    );
    rig.show_title("https://p.test/show", "TvSeries", Some("tt7654321"));
    {
        // Both lists, as a title page has them: leaving the player reads the marks again.
        let mut session = rig.ctx().session.borrow_mut();
        session.all_episodes = vec![Default::default(); 2];
        session.episodes = session.all_episodes.clone();
    }
    for round in 0..120 {
        let episode = 1 + round % 2;
        let ticket = rig.open(&rig.item(Some(episode)));
        rig.start(ticket, &[]);
        rig.finish(ticket);
        match round % 5 {
            0 => switch_source(rig.ctx(), 1),
            1 => rig.change_languages(&["eng", "ara"]),
            2 => rig.change_languages(&["ara", "eng"]),
            3 => drop(build_refresh_job(rig.ctx())),
            _ => std::thread::sleep(Duration::from_millis(4)),
        }
        rig.look();
        let line = if episode == 1 { "one" } else { "two" };
        for ready in &rig.ctx().session.borrow().ready_subtitles {
            let text = std::fs::read_to_string(&ready.url).unwrap_or_default();
            assert!(
                text.is_empty() || text.contains(line),
                "round {round}: {text}"
            );
        }
        if round % 7 == 0 {
            exit_player(rig.ctx(), &rig.bridge.ui, None);
            assert!(rig.ctx().session.borrow().ready_subtitles.is_empty());
        }
    }
    let ticket = rig.open(&rig.item(Some(2)));
    rig.start(ticket, &[]);
    rig.finish(ticket);
    rig.wait_until("the last one's file", |rig| rig.online_labels() == 1);
    let questions = rig.site.shelf().questions.len();
    assert!(questions <= 12, "answers are remembered: {questions}");
}

#[test]
fn online_track_carries_its_language_and_origin() {
    let rig = OnlineRig::new("online_label", &["ara"]);
    rig.site.offer(
        "ar",
        "Sample.Film.2010.AI.WEB-DL.x264-GROUP",
        END_S,
        Some(&body("x")),
    );
    rig.play_film(&[]);
    rig.wait_until("the file", |rig| rig.online_labels() == 1);
    assert_eq!(rig.shown(), "Arabic (online, machine-made)");
    assert_eq!(language("ara").name, "Arabic");
}

#[test]
fn with_turning_on_switched_off_files_are_only_added() {
    let rig = OnlineRig::new("online_not_on", &["ara"]);
    with_arabic(&rig);
    let services = &rig.ctx().services;
    let saved = services.settings.set_auto_select_subtitles(false);
    saved.expect("saved");
    apply_player_language_preferences(services);
    rig.play_film(&[]);
    rig.wait_until("Arabic files", |rig| rig.online_labels() == 3);
    rig.settle();
    assert_eq!(rig.shown(), "Off");
}

/// The viewer chooses the track `chosen` while the site is asked; it stays.
fn keeps_what_the_viewer_chose(rig: &OnlineRig, chosen: Option<i64>, label: &str) {
    with_arabic(rig);
    rig.site.hold_up();
    rig.play_film(&[provided("English", "https://p.test/en.srt")]);
    rig.wait_until("English", |rig| rig.shown() == "English");
    let picked = rig.player.select_track(TrackKind::Subtitle, chosen);
    picked.expect("it can");
    rig.site.go_on();
    rig.wait_until("Arabic files", |rig| rig.online_labels() == 3);
    rig.settle();
    assert_eq!(rig.shown(), label);
}

#[test]
fn a_providers_file_the_viewer_chose_stays() {
    let rig = OnlineRig::new("online_chosen", &["ara", "eng"]);
    keeps_what_the_viewer_chose(&rig, Some(1_000), "English");
}

#[test]
fn subtitles_the_viewer_turned_off_stay_off() {
    let rig = OnlineRig::new("online_turned_off", &["ara", "eng"]);
    keeps_what_the_viewer_chose(&rig, None, "Off");
}

/// The first source is too much for this PC, and the second one can be read as `second` says.
fn with_a_simpler_source(rig: &OnlineRig, second: SeekSupport) {
    let seen = rig.ctx().session.borrow().sources_seen();
    let kinds = [
        (Decoding::Processor, SeekSupport::Seekable),
        (Decoding::GraphicsCard, second),
    ];
    let links = seen.links.into_iter().zip(kinds);
    let links = links.map(|((link, _), (decoding, seek))| {
        let health = LinkHealth::Working {
            size_bytes: None,
            subtitles: Vec::new(),
            seek,
            decoding,
            flaw: None,
        };
        (link, Some(health))
    });
    rig.ctx().session.borrow().live.publish(CheckedOpen {
        links: links.collect(),
        play_index: Some(0),
        subtitles: Vec::new(),
    });
}

fn has_kept_its_files(rig: &OnlineRig, starts: usize) {
    rig.settle();
    assert_eq!(rig.player.played().starts, starts);
    assert_eq!(rig.shown(), "Arabic (online) 1");
    assert_eq!(rig.online_labels(), 3);
    assert_eq!(rig.site.shelf().questions.len(), 1);
    assert_eq!(rig.site.shelf().downloads.len(), 3);
}

#[test]
fn a_smoother_source_keeps_the_files() {
    let rig = OnlineRig::new("online_smoother", &["ara"]);
    with_arabic(&rig);
    let (ctx, ui) = (rig.ctx(), &rig.bridge.ui);
    wire_smoother_switch(ctx, ui);
    rig.play_film(&[]);
    rig.wait_until("Arabic files", |rig| rig.online_labels() == 3);
    with_a_simpler_source(&rig, SeekSupport::Seekable);
    offer_smoother_source(ctx, ui);
    let offer = ui.global::<SmootherSource>();
    assert!(offer.get_offered());
    offer.invoke_switch();
    has_kept_its_files(&rig, 2);
}

#[test]
fn starting_over_keeps_the_files() {
    let rig = OnlineRig::new("online_start_over", &["ara"]);
    with_arabic(&rig);
    let (ctx, ui) = (rig.ctx(), &rig.bridge.ui);
    wire_start_over_confirm(ctx, ui);
    rig.play_film(&[]);
    rig.wait_until("Arabic files", |rig| rig.online_labels() == 3);
    with_a_simpler_source(&rig, SeekSupport::FromStartOnly);
    ui.set_position_ms(3_000_000.0);
    pick_source(ctx, 1);
    let question = ui.global::<StartOverConfirm>();
    assert!(question.get_shown());
    assert_eq!(rig.player.played().starts, 1, "it asks first");
    question.invoke_start_over();
    has_kept_its_files(&rig, 2);
}

/// Sources Focus holds the online files back like the provider's; Subtitles Focus does not outlive
/// the provider's search because of them.
#[test]
fn both_kinds_of_focus_work_with_online_files() {
    let rig = OnlineRig::new("online_focus", &["ara"]);
    with_arabic(&rig);
    let (ctx, ui) = (rig.ctx(), &rig.bridge.ui);
    let ticket = rig.open(&rig.item(None));
    rig.start(ticket, &[]);
    toggle_focus_sources(ctx, ui);
    rig.settle();
    assert!(is_quiet(&rig), "the provider still searches");
    let since = Instant::now().checked_sub(Duration::from_secs(21));
    ctx.session.borrow_mut().online.watch = Watch::Playing {
        since: since.expect("a running PC"),
    };
    rig.wait_until("the question", |rig| !is_quiet(rig));
    rig.settle();
    assert!(rig.site.shelf().downloads.is_empty(), "sources first");
    toggle_focus_subtitles(ctx, ui);
    assert!(ui.get_focus_subtitles());
    rig.wait_until("Arabic files", |rig| rig.online_labels() == 3);
    rig.finish(ticket);
    rig.wait_until("the end", |rig| !rig.bridge.ui.get_subtitles_loading());
    assert!(!ui.get_focus_subtitles());
}

#[test]
fn the_indicator_counts_the_online_files() {
    let rig = OnlineRig::new("online_indicator", &["ara"]);
    with_arabic(&rig);
    rig.site.hold_up_downloads();
    rig.play_film(&[]);
    let status = |rig: &OnlineRig| String::from(rig.bridge.ui.get_subtitles_status());
    rig.wait_until("the count", |rig| {
        status(rig) == "Loading subtitles… (0 of 3)"
    });
    assert!(rig.bridge.ui.get_subtitles_loading());
    rig.site.go_on();
    rig.wait_until("the files", |rig| rig.online_labels() == 3);
    rig.wait_until("the end", |rig| !rig.bridge.ui.get_subtitles_loading());
    assert_eq!(status(&rig), "");
}
