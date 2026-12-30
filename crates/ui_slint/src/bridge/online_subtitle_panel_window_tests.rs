//! The list, and that a file chosen from it does everything a provider's file does.

use std::sync::atomic::Ordering;
use std::time::Duration;

use app_services::SyncStage;
use online_subtitles::{SiteError, SiteTitle, TitleId, TitleKind};
use player_api::{SubtitleDelay, VideoPlayer};
use subtitle_sync::Span;

use super::*;
use crate::bridge::online_subtitle_rig::{provided, text_of, OnlineRig, VIDEO_MS};
use crate::bridge::player_exit::exit_player;
use crate::bridge::stream_opening::switch_source;
use crate::bridge::subtitle_auto_sync::show_stage;
use crate::bridge::test_speech::{dialogue, srt};
use crate::SubtitleTiming;

const END_S: u32 = (VIDEO_MS / 1000) as u32 - 200;
const GROUP: &str = "Sample.Film.2010.1080p.WEB-DL.x264-GROUP";
const OTHER: &str = "Sample.Film.2010.1080p.BluRay.x264-ELSE";

/// Arabic comes from the provider; two files of it are online.
fn rig(label: &str) -> (OnlineRig, String, String) {
    let rig = OnlineRig::new(label, &["ara", "eng"]);
    let body = |line: &str| text_of(line).into_bytes();
    let other = rig
        .site
        .offer("ar", OTHER, END_S + 900, Some(&body("other")));
    let group = rig.site.offer("ar", GROUP, END_S, Some(&body("group")));
    rig.play_film(&[
        provided("Arabic", "https://p.test/ar.srt"),
        provided("English", "https://p.test/en.srt"),
    ]);
    rig.wait_until("the provider's files", |rig| rig.labels().len() == 3);
    (rig, group, other)
}

#[test]
fn the_list_shows_what_there_is_per_language_the_best_first() {
    let (rig, ..) = rig("panel_list");
    assert!(rig.list().get_available());
    assert!(rig.site.shelf().questions.is_empty(), "nobody asked yet");
    rig.open_list();
    assert_eq!(
        rig.row_texts(),
        [
            "Arabic: 2 found".to_owned(),
            format!("{GROUP}: Fits this video's length"),
            format!("{OTHER}: Made for another version"),
            "English: Nothing found".to_owned(),
        ]
    );
    let rows = rig.rows();
    let ways: Vec<(i32, i32)> = rows.iter().map(|r| (r.file_above, r.file_below)).collect();
    assert_eq!(ways, [(-1, 1), (-1, 2), (1, -1), (2, -1)]);
    let asked = rig.site.shelf().questions.len();
    rig.open_list();
    rig.settle();
    assert_eq!(rig.site.shelf().questions.len(), asked, "known already");
}

#[test]
fn choosing_a_file_adds_it_turns_it_on_and_says_so() {
    let (rig, group, other) = rig("panel_choose");
    rig.open_list();
    rig.site.hold_up();
    rig.list().invoke_pick(other.as_str().into());
    assert_eq!(rig.state_of(&other), "Adding…");
    assert_eq!(rig.shown(), "Arabic", "until it is there");
    rig.site.go_on();
    rig.wait_until("the file", |rig| rig.shown() == "Arabic (online)");
    assert_eq!(rig.popup(), "Arabic (online) is on");
    assert_eq!(rig.state_of(&other), "On");
    assert_eq!(rig.state_of(&group), "");

    rig.list().invoke_pick(group.as_str().into());
    rig.wait_until("the next file", |rig| rig.state_of(&group) == "On");
    assert_eq!(rig.state_of(&other), "Added");
    assert_eq!(rig.online_labels(), 2);

    rig.list().invoke_pick(other.as_str().into());
    assert_eq!(rig.state_of(&other), "On", "at once this time");
    assert_eq!(rig.site.shelf().downloads.len(), 2);
}

/// Subtitles in a better liked language that come later do not replace the viewer's choice.
#[test]
fn a_chosen_file_is_not_replaced_by_itself() {
    let rig = OnlineRig::new("panel_keeps", &["ara", "eng"]);
    let english = rig
        .site
        .offer("en", GROUP, END_S, Some(text_of("en").as_bytes()));
    let ticket = rig.open(&rig.item(None));
    rig.start(ticket, &[]);
    rig.open_list();
    rig.list().invoke_pick(english.as_str().into());
    rig.wait_until("English", |rig| rig.shown() == "English (online)");
    rig.bring(ticket, &[provided("Arabic", "https://p.test/ar.srt")]);
    rig.finish(ticket);
    rig.wait_until("Arabic", |rig| rig.labels().contains(&"Arabic".to_owned()));
    rig.settle();
    assert_eq!(rig.shown(), "English (online)");
}

#[test]
fn a_file_that_does_not_load_says_so_and_can_be_tried_again() {
    let (rig, ..) = rig("panel_fails");
    let broken = rig.site.offer("en", GROUP, END_S, None);
    rig.open_list();
    rig.list().invoke_pick(broken.as_str().into());
    rig.wait_until("the failure", |rig| rig.state_of(&broken) == "Didn't load");
    assert_eq!(
        rig.popup(),
        "This subtitle didn't load. Choose another one."
    );
    assert_eq!(rig.shown(), "Arabic", "what was on stays on");

    rig.site.shelf().error = Some(SiteError::Wait {
        wait: Duration::from_secs(700),
    });
    rig.list().invoke_pick(broken.as_str().into());
    assert_eq!(rig.state_of(&broken), "Adding…");
    rig.wait_until("the failure", |rig| rig.state_of(&broken) == "Didn't load");
    assert_eq!(
        rig.popup(),
        "This subtitle didn't load. Try again in 12 minutes."
    );
}

#[test]
fn a_limit_is_told_with_its_time_and_the_site_is_left_alone() {
    let (rig, ..) = rig("panel_limit");
    rig.site.shelf().error = Some(SiteError::Wait {
        wait: Duration::from_secs(700),
    });
    rig.open_list();
    let message = || String::from(rig.list().get_message());
    assert_eq!(
        message(),
        "Online subtitles are taking a break. Try again in 12 minutes."
    );
    assert!(!rig.list().get_can_retry());
    let asked = rig.site.shelf().questions.len();
    rig.open_list();
    assert_eq!(rig.site.shelf().questions.len(), asked, "it is left alone");
}

#[test]
fn a_search_that_failed_can_be_tried_again() {
    let (rig, ..) = rig("panel_retry");
    rig.site.shelf().error = Some(SiteError::Status { status: 500 });
    rig.open_list();
    let message = String::from(rig.list().get_message());
    assert_eq!(message, "thesubtitledb.org gave no usable answer.");
    assert!(rig.list().get_can_retry());
    rig.site.shelf().error = None;
    rig.list().invoke_retry();
    rig.wait_until("the files", |rig| rig.rows().len() == 4);
    assert_eq!(rig.list().get_message().as_str(), "");
}

#[test]
fn without_a_language_the_list_points_to_the_languages() {
    let rig = OnlineRig::new("panel_no_language", &[]);
    rig.play_film(&[]);
    rig.open_list();
    assert!(rig.list().get_no_language());
    assert_eq!(
        rig.list().get_message().as_str(),
        "Choose a subtitle language first."
    );
    rig.change_languages(&["ara"]);
    rig.wait_until("the search", |rig| !rig.site.shelf().questions.is_empty());
    assert!(!rig.list().get_no_language());
}

fn title(id: &str, name: &str, kind: TitleKind) -> SiteTitle {
    SiteTitle {
        id: TitleId::tmdb(id).expect("id"),
        name: name.to_owned(),
        other_names: Vec::new(),
        year: Some(2010),
        kind,
        file_count: 0,
    }
}

#[test]
fn the_viewer_says_which_title_it_is_and_that_holds_for_the_next_episode() {
    let rig = OnlineRig::new("panel_title", &["ara"]);
    rig.site
        .offer("ar", "", END_S, Some(text_of("x").as_bytes()));
    rig.site.shelf().titles = vec![
        title("7", "Another Show", TitleKind::Series),
        title("8", "Sample Show Abroad", TitleKind::Series),
    ];
    rig.show_title("https://p.test/show", "TvSeries", None);
    rig.ctx().session.borrow_mut().episodes = vec![Default::default(); 2];
    let play = |episode| {
        let ticket = rig.open(&rig.item(Some(episode)));
        rig.start(ticket, &[]);
        rig.finish(ticket);
    };
    play(1);
    rig.open_list();
    rig.wait_until("the titles", |rig| rig.list().get_titles().row_count() == 2);
    assert_eq!(rig.list().get_message().as_str(), "Which title is this?");
    assert_eq!(rig.online_labels(), 0, "nothing was guessed");

    rig.list().invoke_pick_title(1);
    let added = "Without a name: Fits this video's length [On]".to_owned();
    rig.wait_until("its file", |rig| rig.row_texts().last() == Some(&added));
    assert_eq!(rig.list().get_chosen_title().as_str(), "Sample Show Abroad");
    let last_asked = || {
        rig.site
            .shelf()
            .questions
            .last()
            .expect("asked")
            .title
            .clone()
    };
    let chosen = TitleId::tmdb("8").expect("id");
    assert_eq!(last_asked(), chosen);

    let searches = rig.site.shelf().searches.len();
    play(2);
    rig.wait_until("the next episode's file", |rig| rig.online_labels() == 1);
    assert_eq!(last_asked(), chosen);
    assert_eq!(rig.site.shelf().searches.len(), searches);

    rig.list().invoke_other_title();
    rig.wait_until("the titles", |rig| rig.list().get_titles().row_count() == 2);
    assert_eq!(rig.list().get_chosen_title().as_str(), "");
    rig.show_title("https://p.test/else", "TvSeries", None);
    assert!(rig.ctx().session.borrow().chosen_title_name().is_none());
}

#[test]
fn an_episode_without_a_number_cannot_be_looked_up() {
    let rig = OnlineRig::new("panel_unnumbered", &["ara"]);
    rig.show_title("https://p.test/show", "TvSeries", Some("tt7654321"));
    rig.ctx().session.borrow_mut().episodes = vec![Default::default(); 2];
    rig.play_film(&[]);
    rig.open_list();
    assert_eq!(
        rig.list().get_message().as_str(),
        "This episode has no number, so it can't be looked up."
    );
    assert!(rig.site.shelf().questions.is_empty());
}

/// Delay by button and key, how long it lasts, and "Match a line".
#[test]
fn the_delay_works_on_a_chosen_file_and_ends_with_it() {
    let (rig, group, other) = rig("panel_delay");
    rig.open_list();
    rig.list().invoke_pick(group.as_str().into());
    rig.wait_until("the file", |rig| rig.state_of(&group) == "On");
    let timing = rig.bridge.ui.global::<SubtitleTiming>();
    assert!(timing.get_available() && timing.get_can_match() && timing.get_can_sync());
    timing.invoke_move(300);
    assert!(timing.invoke_key("z".into(), true, false));
    assert!(timing.invoke_typed("500".into()));
    let delay = || rig.player.played().delay;
    assert_eq!(delay().ms(), 500);

    timing.invoke_match_line();
    rig.wait_until("its lines", |rig| {
        let timing = rig.bridge.ui.global::<SubtitleTiming>();
        timing.get_lines().row_count() == 1
    });
    let line = timing.get_lines().row_data(0).expect("a line");
    assert_eq!(line.text.as_str(), "group");
    timing.invoke_choose_line(0);
    rig.look();
    timing.invoke_reset();
    assert_eq!(delay(), SubtitleDelay::NONE);

    // The usual rule: a shift stays for another source and another file, and ends with the video.
    timing.invoke_move(-200);
    switch_source(rig.ctx(), 1);
    rig.settle();
    let playback = rig.ctx().services.playback.as_ref().expect("a player");
    assert_eq!(playback.subtitle_delay().ms(), -200);
    rig.wait_until("the list", |rig| rig.rows().len() == 4);
    rig.list().invoke_pick(other.as_str().into());
    rig.wait_until("the other file", |rig| rig.state_of(&other) == "On");
    assert_eq!(playback.subtitle_delay().ms(), -200);
    exit_player(rig.ctx(), &rig.bridge.ui, None);
    rig.play_film(&[]);
    assert_eq!(playback.subtitle_delay(), SubtitleDelay::NONE);
}

/// People talk; the best file was made for a film that ran at 25 pictures a second and starts late,
/// the next one belongs to another film.
#[test]
fn the_automatic_sync_works_on_a_chosen_file_and_a_refusal_leads_to_the_next() {
    let speed = 25.0 / 24.0;
    let faster = |ms: i64| (ms as f64 / speed) as i64;
    let said = dialogue(1);
    let fast: Vec<Span> = said
        .iter()
        .map(|line| Span {
            start_ms: faster(line.start_ms),
            end_ms: faster(line.end_ms),
        })
        .collect();
    let rig = OnlineRig::saying("panel_sync", &["ara"], said);
    let wrong = srt(&dialogue(77), 0);
    let wrong = rig.site.offer("ar", GROUP, END_S, Some(wrong.as_bytes()));
    let right = srt(&fast, 0);
    let right = rig.site.offer("ar", OTHER, END_S, Some(right.as_bytes()));
    rig.play_film(&[]);
    rig.wait_until("both files", |rig| rig.online_labels() == 2);
    assert_eq!(rig.shown(), "Arabic (online) 1");

    let timing = rig.bridge.ui.global::<SubtitleTiming>();
    let sync = || {
        timing.invoke_sync();
        rig.wait_until("the sync's end", |rig| {
            let timing = rig.bridge.ui.global::<SubtitleTiming>();
            !timing.get_syncing() && !timing.get_sync_goes_on()
        });
    };
    sync();
    assert!(timing.get_sync_refused(), "{}", timing.get_sync_text());
    assert_eq!(rig.player.played().delay, SubtitleDelay::NONE);

    rig.open_list();
    assert_eq!(rig.state_of(&wrong), "On");
    let next = rig.rows()[1].file_below;
    let next = &rig.rows()[usize::try_from(next).expect("a next file")];
    assert_eq!(next.address, right.as_str());
    rig.list().invoke_pick(next.address.clone());
    assert_eq!(rig.state_of(&right), "On");
    sync();
    let found = rig.player.played().delay;
    assert!((found.speed() - speed).abs() < 1e-6, "{found:?}");
    assert!(!timing.get_sync_refused());
}

/// The first minutes were not enough: it goes on while the video runs and answers for the online
/// file, and choosing the next file from the list ends it.
#[test]
fn a_sync_that_goes_on_while_watching_works_on_a_chosen_file() {
    let said = dialogue(1);
    let late = srt(&said, 2_000);
    let rig = OnlineRig::saying("panel_goes_on", &["ara"], said);
    rig.site.offer("ar", GROUP, END_S, Some(late.as_bytes()));
    let other = srt(&dialogue(77), 0);
    let other = rig.site.offer("ar", OTHER, END_S, Some(other.as_bytes()));
    rig.play_film(&[]);
    rig.wait_until("both files", |rig| rig.online_labels() == 2);
    let timing = rig.bridge.ui.global::<SubtitleTiming>();
    let go_on_listening = || {
        rig.player.is_sound_held.store(true, Ordering::SeqCst);
        timing.invoke_sync();
        show_stage(rig.ctx(), SyncStage::WhileWatching);
        assert!(timing.get_sync_goes_on());
    };
    go_on_listening();
    rig.player.is_sound_held.store(false, Ordering::SeqCst);
    rig.wait_until("the answer", |_| {
        !timing.get_sync_goes_on() && !timing.get_syncing()
    });
    let moved = rig.player.played().delay.ms();
    assert!((moved + 2_000).abs() <= 150, "{moved}");
    assert_eq!(rig.popup(), "Subtitles synced");

    timing.invoke_reset();
    go_on_listening();
    rig.open_list();
    rig.list().invoke_pick(other.as_str().into());
    rig.wait_until("its end", |_| !timing.get_sync_goes_on());
    rig.player.is_sound_held.store(false, Ordering::SeqCst);
    rig.settle();
    assert_eq!(rig.state_of(&other), "On");
    assert_eq!(rig.player.played().delay, SubtitleDelay::NONE);
}

/// The same bytes from the site and from the provider become the same saved text, whatever the
/// encoding and format.
fn reads_like_a_providers(kind: &str, body: &[u8]) {
    let rig = OnlineRig::new(&format!("panel_arabic_{kind}"), &["ara"]);
    rig.site.offer("ar", GROUP, END_S, Some(body));
    rig.play_film(&[]);
    rig.wait_until(kind, |rig| rig.shown() == "Arabic (online)");
    let shown = rig.player.shown_subtitle_file().expect("on").url;
    let text = std::fs::read_to_string(&shown).expect("UTF-8");
    assert!(text.contains(GREETING), "{kind}: {text}");
    let ending = std::path::Path::new(&shown).extension();
    assert!(ending.is_some_and(|ending| ending == kind), "{shown}");
    let same = subtitle_store::normalize_subtitle(body, "Arabic").expect("readable");
    assert_eq!(same.text, text, "{kind}: as from a provider");
}

/// "Hello" in Arabic.
const GREETING: &str = "\u{0645}\u{0631}\u{062d}\u{0628}\u{0627}";

#[test]
fn an_arabic_file_in_an_old_encoding_reads_like_a_providers() {
    // The greeting in Windows-1256.
    let old: &[u8] = &[0xE3, 0xD1, 0xCD, 0xC8, 0xC7];
    let mut srt = Vec::new();
    for n in 1..=9 {
        srt.extend(format!("{n}\r\n00:00:0{n},000 --> 00:00:0{n},900\r\n").bytes());
        srt.extend(old);
        srt.extend(b"\r\n\r\n");
    }
    reads_like_a_providers("srt", &srt);
}

#[test]
fn an_arabic_vtt_file_reads_like_a_providers() {
    let vtt = format!("WEBVTT\n\n00:01.000 --> 00:04.000\n{GREETING}\n");
    reads_like_a_providers("vtt", vtt.as_bytes());
}

#[test]
fn an_arabic_ass_file_reads_like_a_providers() {
    let ass = format!(
        "[Script Info]\nScriptType: v4.00+\n\n[Events]\nFormat: Layer, Start, End, Style, Name, \
         MarginL, MarginR, MarginV, Effect, Text\nDialogue: 0,0:00:01.00,0:00:04.00,Default,,0,0,0,,{GREETING}\n"
    );
    reads_like_a_providers("ass", ass.as_bytes());
}
