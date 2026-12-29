//! Answers reaching the UI thread through `apply_event`, against a real (headless) window and
//! real services: a late title answer meeting the viewer's choice of language group.

use std::sync::Arc;

use core_model::{DubStatus, LoadDetails, ResumePointer, SearchResult, WatchProgress};
use player_api::{PlaybackRequest, PlaybackStatus, PlayerError, VideoPlayer};
use slint::{ComponentHandle, Model};
use storage::{ResumeStore, WatchProgressStore};

use super::apply_event;
use crate::bridge::details_callbacks::wire_details;
use crate::bridge::details_page::details_page;
use crate::bridge::dub_picker::{show_preferred_dub, wire_dub_picker};
use crate::bridge::session::DetailsTarget;
use crate::bridge::test_bridge::TestBridge;
use crate::bridge::title_search::SearchSummary;
use crate::request_tickets::{RequestKind, Ticket};
use crate::ui_events::{DetailsPage, UiEvent};
use crate::{DubChoice, PreferredDub};

struct QuietPlayer;

impl VideoPlayer for QuietPlayer {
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
        Ok(())
    }
    fn status(&self) -> PlaybackStatus {
        PlaybackStatus::default()
    }
}

/// An anime listed twice, subbed first and dubbed second, as one provider sent it.
const ANIME: &str = r#"{
  "name": "Example Academy",
  "url": "https://anime.test/academy",
  "apiName": "SampleCine",
  "type": "Anime",
  "episodes": {
    "Subbed": [
      {"data": "sub-1", "name": "Arrival", "season": 1, "episode": 1},
      {"data": "sub-2", "name": "Lessons", "season": 1, "episode": 2}
    ],
    "Dubbed": [
      {"data": "dub-1", "name": "Arrival", "season": 1, "episode": 1},
      {"data": "dub-2", "name": "Lessons", "season": 1, "episode": 2}
    ]
  }
}"#;

fn anime_page(bridge: &TestBridge) -> DetailsPage {
    let details: LoadDetails = serde_json::from_str(ANIME).expect("load reply");
    let target = DetailsTarget {
        provider: "SampleCine".to_owned(),
        url: details.url.clone(),
        media_type: "Anime".to_owned(),
        ..DetailsTarget::default()
    };
    details_page(&bridge.ctx.services, target, details, String::new())
}

/// A title answer reaching the UI thread, as the event pump hands it over.
fn deliver(bridge: &TestBridge, ticket: Ticket, page: DetailsPage) {
    apply_event(
        &bridge.ctx,
        &bridge.ui,
        UiEvent::DetailsLoaded(ticket, Box::new(page)),
    );
}

fn shown_episodes(bridge: &TestBridge) -> Vec<String> {
    let session = bridge.ctx.session.borrow();
    session
        .episodes
        .iter()
        .map(|row| row.data.clone())
        .collect()
}

/// The viewer opened the title twice (the first answer is late) and picked the dub on the page
/// the second answer showed. The late answer must not reset the page to the sub, nor bring back
/// the sub episodes that play, next and previous walk through.
#[test]
fn a_late_answer_for_the_title_does_not_undo_the_group_the_viewer_picked() {
    let bridge = TestBridge::new("late_details_dub");
    wire_dub_picker(&bridge.ctx, &bridge.ui);
    let late = bridge.ctx.issue_ticket(RequestKind::Details);
    let current = bridge.ctx.issue_ticket(RequestKind::Details);
    // Both answers were built on workers before the pick, so both open on the Sub.
    let late_page = anime_page(&bridge);
    let page = anime_page(&bridge);
    deliver(&bridge, current, page);
    assert_eq!(
        shown_episodes(&bridge),
        ["sub-1", "sub-2"],
        "Sub by default"
    );

    bridge.ui.global::<DubChoice>().invoke_chosen(1);
    assert_eq!(shown_episodes(&bridge), ["dub-1", "dub-2"]);

    deliver(&bridge, late, late_page);
    assert_eq!(
        shown_episodes(&bridge),
        ["dub-1", "dub-2"],
        "the late answer brought the sub episodes back"
    );
    assert_eq!(
        bridge.ctx.session.borrow().details.dub,
        Some(DubStatus::Dubbed)
    );
    assert_eq!(bridge.ui.global::<DubChoice>().get_active(), 1);
    let remembered = bridge
        .ctx
        .services
        .library
        .dub_choice("SampleCine", "https://anime.test/academy")
        .expect("reads");
    assert_eq!(
        remembered,
        Some(DubStatus::Dubbed),
        "the pick is remembered for the title"
    );
}

/// Opening the title again after picking the dub opens it on the dub (the remembered choice wins
/// over the Sub default), and the pills show it.
#[test]
fn reopening_the_title_opens_the_group_picked_last_time() {
    let bridge = TestBridge::new("reopen_dub");
    wire_dub_picker(&bridge.ctx, &bridge.ui);
    let first = bridge.ctx.issue_ticket(RequestKind::Details);
    let page = anime_page(&bridge);
    deliver(&bridge, first, page);
    bridge.ui.global::<DubChoice>().invoke_chosen(1);

    let again = bridge.ctx.issue_ticket(RequestKind::Details);
    let page = anime_page(&bridge);
    deliver(&bridge, again, page);
    assert_eq!(shown_episodes(&bridge), ["dub-1", "dub-2"]);
    assert_eq!(bridge.ui.global::<DubChoice>().get_active(), 1);
}

/// An anime with `subbed` sub episodes and `dubbed` dub episodes, all in season 1.
fn long_anime(subbed: u32, dubbed: u32) -> String {
    let group = |prefix: &str, count: u32| -> String {
        (1..=count)
            .map(|n| format!(r#"{{"data": "{prefix}-{n}", "season": 1, "episode": {n}}}"#))
            .collect::<Vec<_>>()
            .join(",")
    };
    format!(
        r#"{{"name": "Example Saga", "url": "https://anime.test/saga", "apiName": "SampleCine",
            "type": "Anime", "episodes": {{"Subbed": [{}], "Dubbed": [{}]}}}}"#,
        group("sub", subbed),
        group("dub", dubbed)
    )
}

fn page_of(bridge: &TestBridge, reply: &str) -> DetailsPage {
    let details: LoadDetails = serde_json::from_str(reply).expect("load reply");
    let target = DetailsTarget {
        provider: "SampleCine".to_owned(),
        url: details.url.clone(),
        media_type: "Anime".to_owned(),
        ..DetailsTarget::default()
    };
    details_page(&bridge.ctx.services, target, details, String::new())
}

/// The range shown after switching from the sub's episodes 41-60 to a dub of `dubbed` episodes.
fn chunk_after_switch(label: &str, dubbed: u32) -> usize {
    let bridge = TestBridge::new(label);
    wire_dub_picker(&bridge.ctx, &bridge.ui);
    let ticket = bridge.ctx.issue_ticket(RequestKind::Details);
    deliver(&bridge, ticket, page_of(&bridge, &long_anime(60, dubbed)));
    bridge.ctx.session.borrow_mut().details.episode_chunk = 2;
    bridge.ui.global::<DubChoice>().invoke_chosen(1);
    let chunk = bridge.ctx.session.borrow().details.episode_chunk;
    chunk
}

/// D3: the viewer looks at episodes 41-60 of the sub and switches to the dub: the official app
/// keeps that range.
#[test]
fn switching_group_keeps_the_episode_range() {
    assert_eq!(chunk_after_switch("keep_range", 60), 2);
}

/// D3: when the dub has fewer episodes, the range with the closest start is shown instead.
#[test]
fn switching_to_a_shorter_group_shows_the_closest_range() {
    assert_eq!(chunk_after_switch("closest_range", 30), 1);
}

/// D2: the group a title opens on is stored for it, so changing the default afterwards does not
/// change the title (the official `postEpisodeRange` stores it on every showing).
#[test]
fn a_title_keeps_the_group_it_opened_on_when_the_default_changes() {
    let bridge = TestBridge::new("sticky_group");
    let first = bridge.ctx.issue_ticket(RequestKind::Details);
    deliver(&bridge, first, anime_page(&bridge));
    assert_eq!(shown_episodes(&bridge), ["sub-1", "sub-2"]);

    bridge
        .ctx
        .services
        .settings
        .set_preferred_dub(DubStatus::Dubbed)
        .expect("saves");
    let again = bridge.ctx.issue_ticket(RequestKind::Details);
    deliver(&bridge, again, anime_page(&bridge));
    assert_eq!(
        shown_episodes(&bridge),
        ["sub-1", "sub-2"],
        "the title kept its group"
    );

    let other = bridge.ctx.issue_ticket(RequestKind::Details);
    deliver(&bridge, other, page_of(&bridge, &long_anime(2, 2)));
    assert_eq!(
        shown_episodes(&bridge),
        ["dub-1", "dub-2"],
        "a title never opened before follows the new default"
    );
}

fn plant_resume_episode(bridge: &TestBridge, media_key: &str, episode: i32) {
    WatchProgressStore::new(Arc::clone(&bridge.database))
        .save(&WatchProgress {
            provider: "SampleCine".to_owned(),
            media_key: media_key.to_owned(),
            title: "Example Academy".to_owned(),
            detail_url: "https://anime.test/academy".to_owned(),
            position_ms: 300_000,
            duration_ms: 1_440_000,
            updated_at_ms: 1_000,
            season: Some(1),
            episode: Some(episode),
            ..WatchProgress::default()
        })
        .expect("saves progress");
    ResumeStore::new(Arc::clone(&bridge.database))
        .save(&ResumePointer {
            provider: "SampleCine".to_owned(),
            detail_url: "https://anime.test/academy".to_owned(),
            media_key: media_key.to_owned(),
            title: "Example Academy".to_owned(),
            poster_url: None,
            season: Some(1),
            episode: Some(episode),
            updated_at_ms: 1_000,
        })
        .expect("saves pointer");
}

#[test]
fn resume_after_switching_dub_group_plays_resumed_episode_in_its_group() {
    let bridge = TestBridge::with_player("resume_cross_dub", Arc::new(QuietPlayer));
    wire_details(&bridge.ctx, &bridge.ui);
    plant_resume_episode(&bridge, "dub-2", 2);

    let ticket = bridge.ctx.issue_ticket(RequestKind::Details);
    deliver(&bridge, ticket, anime_page(&bridge));
    assert_eq!(shown_episodes(&bridge), ["sub-1", "sub-2"]);

    bridge.ui.invoke_resume_details();
    let (target_key, shown_dub) = {
        let session = bridge.ctx.session.borrow();
        (
            session.target.as_ref().map(|item| item.media_key.clone()),
            session.details.dub,
        )
    };
    bridge.ctx.session.borrow_mut().abandon_open();

    assert_eq!(target_key.as_deref(), Some("dub-2"));
    assert_eq!(shown_dub, Some(DubStatus::Dubbed));
    assert_eq!(shown_episodes(&bridge), ["dub-1", "dub-2"]);
    assert_eq!(bridge.ui.global::<DubChoice>().get_active(), 1);
}

#[test]
fn single_group_title_does_not_lock_dub_choice_before_other_group_arrives() {
    let bridge = TestBridge::new("single_group_no_lock");
    bridge
        .ctx
        .services
        .settings
        .set_preferred_dub(DubStatus::Dubbed)
        .expect("saves");
    let sub_only = r#"{
      "name": "Example Academy",
      "url": "https://anime.test/academy",
      "apiName": "SampleCine",
      "type": "Anime",
      "episodes": {
        "Subbed": [
          {"data": "sub-1", "name": "Arrival", "season": 1, "episode": 1}
        ]
      }
    }"#;
    let first = bridge.ctx.issue_ticket(RequestKind::Details);
    deliver(&bridge, first, page_of(&bridge, sub_only));
    assert_eq!(shown_episodes(&bridge), ["sub-1"]);
    assert_eq!(
        bridge
            .ctx
            .services
            .library
            .dub_choice("SampleCine", "https://anime.test/academy")
            .expect("reads"),
        None,
        "a single-group title must not lock a choice before the other group exists"
    );

    let second = bridge.ctx.issue_ticket(RequestKind::Details);
    deliver(&bridge, second, anime_page(&bridge));
    assert_eq!(shown_episodes(&bridge), ["dub-1", "dub-2"]);
}

#[test]
fn poster_badge_toggles_persist_and_reload_on_startup() {
    let bridge = TestBridge::new("poster_badge_toggles");
    wire_dub_picker(&bridge.ctx, &bridge.ui);
    show_preferred_dub(&bridge.ui, &bridge.ctx.services);
    let preferred = bridge.ui.global::<PreferredDub>();
    assert!(preferred.get_show_dub_badges());
    assert!(preferred.get_show_sub_badges());

    preferred.invoke_set_show_dub_badges(false);
    preferred.invoke_set_show_sub_badges(false);
    assert!(!preferred.get_show_dub_badges());
    assert!(!preferred.get_show_sub_badges());
    assert!(!bridge
        .ctx
        .services
        .settings
        .show_dub_badges()
        .expect("reads"));
    assert!(!bridge
        .ctx
        .services
        .settings
        .show_sub_badges()
        .expect("reads"));

    preferred.set_show_dub_badges(true);
    show_preferred_dub(&bridge.ui, &bridge.ctx.services);
    assert!(!preferred.get_show_dub_badges());
}

fn anime_search_summary(query: &str) -> SearchSummary {
    let hit = |name: &str, statuses: &[DubStatus]| SearchResult {
        name: name.to_owned(),
        url: format!("https://anime.test/{name}"),
        api_name: "SampleCine".to_owned(),
        dub_status: statuses.to_vec(),
        ..SearchResult::default()
    };
    SearchSummary {
        query: query.to_owned(),
        items: vec![
            hit("PlainMovie", &[]),
            hit("SubOnly", &[DubStatus::Subbed]),
            hit("DubOnly", &[DubStatus::Dubbed]),
            hit("BothGroups", &[DubStatus::Subbed, DubStatus::Dubbed]),
        ],
        failed: Vec::new(),
        asked: 1,
    }
}

fn search_titles(bridge: &TestBridge) -> Vec<String> {
    let model = bridge.ui.get_search_items();
    (0..model.row_count())
        .filter_map(|row| model.row_data(row))
        .map(|item| item.title.to_string())
        .collect()
}

#[test]
fn search_filters_anime_by_enabled_dub_statuses_and_keeps_untagged_titles() {
    let bridge = TestBridge::new("search_dub_filter");
    bridge.ui.set_tab(2);
    bridge
        .ctx
        .services
        .settings
        .set_search_dub_filter(&[DubStatus::Subbed])
        .expect("saves");
    let ticket = bridge.ctx.issue_ticket(RequestKind::Search);
    apply_event(
        &bridge.ctx,
        &bridge.ui,
        UiEvent::SearchLoaded(ticket, anime_search_summary("saga")),
    );
    assert_eq!(
        search_titles(&bridge),
        ["PlainMovie", "SubOnly", "BothGroups"]
    );
}

#[test]
fn toggling_dub_filter_updates_shown_search_results_in_place() {
    let bridge = TestBridge::new("search_dub_toggle_live");
    bridge.ui.set_tab(2);
    wire_dub_picker(&bridge.ctx, &bridge.ui);
    show_preferred_dub(&bridge.ui, &bridge.ctx.services);
    let ticket = bridge.ctx.issue_ticket(RequestKind::Search);
    apply_event(
        &bridge.ctx,
        &bridge.ui,
        UiEvent::SearchLoaded(ticket, anime_search_summary("saga")),
    );
    assert_eq!(search_titles(&bridge).len(), 4);

    let preferred = bridge.ui.global::<PreferredDub>();
    preferred.invoke_toggle_search_dub("Dub".into());
    assert!(!preferred.get_search_show_dub());
    assert_eq!(
        search_titles(&bridge),
        ["PlainMovie", "SubOnly", "BothGroups"]
    );

    preferred.invoke_toggle_search_dub("Sub".into());
    assert_eq!(search_titles(&bridge), ["PlainMovie"]);
}

/// Deterministic interleaving: a search is launched, a second search replaces it, and the viewer
/// disables Dub before either answer arrives. The current answer applies the new filter and the
/// stale answer is dropped.
#[test]
fn changing_dub_filter_while_search_is_in_flight_applies_new_filter_and_drops_stale_tickets() {
    let bridge = TestBridge::new("search_dub_inflight_race");
    bridge.ui.set_tab(2);
    wire_dub_picker(&bridge.ctx, &bridge.ui);
    show_preferred_dub(&bridge.ui, &bridge.ctx.services);
    let stale = bridge.ctx.issue_ticket(RequestKind::Search);
    let current = bridge.ctx.issue_ticket(RequestKind::Search);

    bridge
        .ui
        .global::<PreferredDub>()
        .invoke_toggle_search_dub("Sub".into());

    apply_event(
        &bridge.ctx,
        &bridge.ui,
        UiEvent::SearchLoaded(current, anime_search_summary("current")),
    );
    assert_eq!(
        search_titles(&bridge),
        ["PlainMovie", "DubOnly", "BothGroups"]
    );

    let stale_summary = SearchSummary {
        query: "stale".to_owned(),
        items: vec![SearchResult {
            name: "StaleHit".to_owned(),
            ..SearchResult::default()
        }],
        failed: Vec::new(),
        asked: 1,
    };
    apply_event(
        &bridge.ctx,
        &bridge.ui,
        UiEvent::SearchLoaded(stale, stale_summary),
    );
    assert_eq!(
        search_titles(&bridge),
        ["PlainMovie", "DubOnly", "BothGroups"]
    );
}

fn series_with_upcoming(past_ms: i64, future_ms: i64) -> LoadDetails {
    LoadDetails {
        name: "Example Series".to_owned(),
        url: "https://series.test/example".to_owned(),
        api_name: "SampleCine".to_owned(),
        media_type: Some("TvSeries".to_owned()),
        data_url: Some("https://series.test/fallback".to_owned()),
        episodes: vec![
            core_model::EpisodeInfo {
                data: "ep-1".to_owned(),
                name: Some("Pilot".to_owned()),
                season: Some(2),
                episode: Some(1),
                date_ms: Some(past_ms),
                ..core_model::EpisodeInfo::default()
            },
            core_model::EpisodeInfo {
                data: "ep-2".to_owned(),
                name: Some("Tomorrow".to_owned()),
                season: Some(2),
                episode: Some(2),
                date_ms: Some(future_ms),
                ..core_model::EpisodeInfo::default()
            },
            core_model::EpisodeInfo {
                data: "ep-3".to_owned(),
                name: Some("Mystery [UPCOMING]".to_owned()),
                season: Some(2),
                episode: Some(3),
                date_ms: None,
                ..core_model::EpisodeInfo::default()
            },
        ],
        ..LoadDetails::default()
    }
}

fn deliver_series(bridge: &TestBridge, details: LoadDetails) {
    let target = DetailsTarget {
        provider: "SampleCine".to_owned(),
        url: details.url.clone(),
        media_type: "TvSeries".to_owned(),
        ..DetailsTarget::default()
    };
    let page = details_page(&bridge.ctx.services, target, details, String::new());
    let ticket = bridge.ctx.issue_ticket(RequestKind::Details);
    deliver(bridge, ticket, page);
}

#[test]
fn clicking_upcoming_episode_blocks_playback_and_shows_notice() {
    let bridge = TestBridge::with_player("upcoming_click_guard", Arc::new(QuietPlayer));
    wire_details(&bridge.ctx, &bridge.ui);
    let now = bridge.ctx.services.clock.now_ms();
    deliver_series(
        &bridge,
        series_with_upcoming(now - 86_400_000, now + 3 * 86_400_000),
    );

    bridge.ui.invoke_play_episode(1);
    assert!(bridge.ctx.session.borrow().target.is_none());
    let dated_notice = bridge.ui.get_notice().to_string();
    assert!(
        dated_notice.contains("Episode 2 hasn't aired yet") && dated_notice.contains("Upcoming in"),
        "unexpected notice: {dated_notice}"
    );

    bridge.ui.invoke_play_episode(2);
    assert!(bridge.ctx.session.borrow().target.is_none());
    assert_eq!(
        bridge.ui.get_notice().as_str(),
        "Episode 3 hasn't aired yet."
    );
    let saved = WatchProgressStore::new(Arc::clone(&bridge.database))
        .recent(10)
        .expect("reads progress");
    assert!(saved.is_empty());
}

#[test]
fn playing_season_with_only_upcoming_episodes_does_not_open_stream() {
    let bridge = TestBridge::with_player("upcoming_only_season", Arc::new(QuietPlayer));
    wire_details(&bridge.ctx, &bridge.ui);
    let now = bridge.ctx.services.clock.now_ms();
    let mut details = series_with_upcoming(now - 86_400_000, now + 3 * 86_400_000);
    details.episodes.remove(0);
    deliver_series(&bridge, details);

    assert_eq!(bridge.ui.get_play_label().as_str(), "Upcoming");
    bridge.ui.invoke_play_details();
    assert!(bridge.ctx.session.borrow().target.is_none());
    assert_eq!(
        bridge.ui.get_notice().as_str(),
        "No aired episodes in this season yet."
    );
}

#[test]
fn resume_pointer_on_upcoming_episode_is_hidden_on_details_page() {
    let bridge = TestBridge::new("upcoming_resume_hidden");
    let now = bridge.ctx.services.clock.now_ms();
    let details = series_with_upcoming(now - 86_400_000, now + 3 * 86_400_000);
    ResumeStore::new(Arc::clone(&bridge.database))
        .save(&ResumePointer {
            provider: "SampleCine".to_owned(),
            detail_url: details.url.clone(),
            media_key: "ep-2".to_owned(),
            title: details.name.clone(),
            poster_url: None,
            season: Some(2),
            episode: Some(2),
            updated_at_ms: now - 1_000,
        })
        .expect("saves stale pointer");
    WatchProgressStore::new(Arc::clone(&bridge.database))
        .save(&WatchProgress {
            provider: "SampleCine".to_owned(),
            media_key: "ep-2".to_owned(),
            title: details.name.clone(),
            detail_url: details.url.clone(),
            position_ms: 120_000,
            duration_ms: 2_400_000,
            updated_at_ms: now - 1_000,
            season: Some(2),
            episode: Some(2),
            ..WatchProgress::default()
        })
        .expect("saves stale progress");

    deliver_series(&bridge, details);
    assert!(bridge.ui.get_resume_label().is_empty());
    assert!(bridge
        .ctx
        .session
        .borrow()
        .details
        .resume_media_key
        .is_none());
}

#[test]
fn resume_details_survives_rotated_episode_data_without_falling_back_to_episode_one() {
    let bridge = TestBridge::with_player("resume_rotated_payload", Arc::new(QuietPlayer));
    wire_details(&bridge.ctx, &bridge.ui);
    let details = LoadDetails {
        name: "Example Sorcery".to_owned(),
        url: "https://anime.test/sorcery".to_owned(),
        api_name: "SampleCine".to_owned(),
        media_type: Some("Anime".to_owned()),
        episodes: vec![
            core_model::EpisodeInfo {
                data: "ep-1-v2".to_owned(),
                name: Some("Opening".to_owned()),
                season: Some(1),
                episode: Some(1),
                dub: DubStatus::Subbed,
                ..core_model::EpisodeInfo::default()
            },
            core_model::EpisodeInfo {
                data: "ep-59-v2".to_owned(),
                name: Some("Sendai Arc".to_owned()),
                season: Some(1),
                episode: Some(59),
                dub: DubStatus::Subbed,
                ..core_model::EpisodeInfo::default()
            },
        ],
        ..LoadDetails::default()
    };
    ResumeStore::new(Arc::clone(&bridge.database))
        .save(&ResumePointer {
            provider: "SampleCine".to_owned(),
            detail_url: details.url.clone(),
            media_key: "ep-59-v1".to_owned(),
            title: details.name.clone(),
            poster_url: None,
            season: Some(1),
            episode: Some(59),
            updated_at_ms: 1_000,
        })
        .expect("saves rotated resume pointer");
    WatchProgressStore::new(Arc::clone(&bridge.database))
        .save(&WatchProgress {
            provider: "SampleCine".to_owned(),
            media_key: "ep-59-v1".to_owned(),
            title: details.name.clone(),
            detail_url: details.url.clone(),
            position_ms: 300_000,
            duration_ms: 1_440_000,
            updated_at_ms: 1_000,
            season: Some(1),
            episode: Some(59),
            ..WatchProgress::default()
        })
        .expect("saves rotated progress");

    deliver_series(&bridge, details);
    assert_eq!(bridge.ui.get_details_resume_key().as_str(), "ep-59-v2");

    bridge.ui.invoke_resume_details();
    let played = bridge.ctx.session.borrow().target.clone();
    bridge.ctx.session.borrow_mut().abandon_open();

    let played = played.expect("resumed episode 59");
    assert_eq!(played.media_key, "ep-59-v2");
    assert_eq!(played.episode, Some(59));
}

#[test]
fn resume_details_for_missing_episode_warns_instead_of_playing_episode_one() {
    let bridge = TestBridge::with_player("resume_missing_ep", Arc::new(QuietPlayer));
    wire_details(&bridge.ctx, &bridge.ui);
    let details = LoadDetails {
        name: "Example Sorcery".to_owned(),
        url: "https://anime.test/sorcery-missing".to_owned(),
        api_name: "SampleCine".to_owned(),
        media_type: Some("Anime".to_owned()),
        episodes: vec![core_model::EpisodeInfo {
            data: "ep-1".to_owned(),
            name: Some("Opening".to_owned()),
            season: Some(1),
            episode: Some(1),
            dub: DubStatus::Subbed,
            ..core_model::EpisodeInfo::default()
        }],
        ..LoadDetails::default()
    };
    ResumeStore::new(Arc::clone(&bridge.database))
        .save(&ResumePointer {
            provider: "SampleCine".to_owned(),
            detail_url: details.url.clone(),
            media_key: "ep-59-gone".to_owned(),
            title: details.name.clone(),
            poster_url: None,
            season: Some(1),
            episode: Some(59),
            updated_at_ms: 1_000,
        })
        .expect("saves missing resume pointer");
    WatchProgressStore::new(Arc::clone(&bridge.database))
        .save(&WatchProgress {
            provider: "SampleCine".to_owned(),
            media_key: "ep-59-gone".to_owned(),
            title: details.name.clone(),
            detail_url: details.url.clone(),
            position_ms: 300_000,
            duration_ms: 1_440_000,
            updated_at_ms: 1_000,
            season: Some(1),
            episode: Some(59),
            ..WatchProgress::default()
        })
        .expect("saves missing progress");

    deliver_series(&bridge, details);
    bridge.ui.invoke_resume_details();

    assert!(
        bridge.ctx.session.borrow().target.is_none(),
        "must not silently fall back to Episode 1"
    );
    assert!(
        bridge.ui.get_notice().as_str().contains("no longer listed"),
        "expected missing episode notice, got: {}",
        bridge.ui.get_notice()
    );
}

#[test]
fn newest_first_anime_provider_auto_advances_ascending_not_backwards_to_episode_one() {
    let bridge = TestBridge::with_player("newest_first_next", Arc::new(QuietPlayer));
    wire_details(&bridge.ctx, &bridge.ui);
    let details = LoadDetails {
        name: "Example Reverse".to_owned(),
        url: "https://anime.test/reverse".to_owned(),
        api_name: "SampleCine".to_owned(),
        media_type: Some("Anime".to_owned()),
        episodes: vec![
            core_model::EpisodeInfo {
                data: "ep-3".to_owned(),
                season: Some(1),
                episode: Some(3),
                dub: DubStatus::Subbed,
                ..core_model::EpisodeInfo::default()
            },
            core_model::EpisodeInfo {
                data: "ep-2".to_owned(),
                season: Some(1),
                episode: Some(2),
                dub: DubStatus::Subbed,
                ..core_model::EpisodeInfo::default()
            },
            core_model::EpisodeInfo {
                data: "ep-1".to_owned(),
                season: Some(1),
                episode: Some(1),
                dub: DubStatus::Subbed,
                ..core_model::EpisodeInfo::default()
            },
        ],
        ..LoadDetails::default()
    };

    deliver_series(&bridge, details);
    assert_eq!(shown_episodes(&bridge), ["ep-1", "ep-2", "ep-3"]);

    // Index 1 in canonical ascending order is Episode 2; its next episode must be Episode 3.
    bridge.ui.invoke_play_episode(1);
    let played = bridge.ctx.session.borrow().target.clone();
    bridge.ctx.session.borrow_mut().abandon_open();

    let played = played.expect("played episode 2");
    assert_eq!(played.media_key, "ep-2");
    assert_eq!(played.episode, Some(2));
    assert_eq!(
        played
            .next_episode
            .map(|next| (next.media_key, next.episode)),
        Some(("ep-3".to_owned(), Some(3)))
    );
}

#[test]
fn playback_and_stream_start_debug_breadcrumbs_include_episode_source_and_redacted_url() {
    let bridge = TestBridge::with_player("debug_breadcrumbs", Arc::new(QuietPlayer));
    wire_details(&bridge.ctx, &bridge.ui);
    let details = LoadDetails {
        name: "Example Sorcery".to_owned(),
        url: "https://anime.test/sorcery-logs".to_owned(),
        api_name: "SampleCine".to_owned(),
        media_type: Some("Anime".to_owned()),
        episodes: vec![core_model::EpisodeInfo {
            data: "ep-59-secret-payload".to_owned(),
            season: Some(1),
            episode: Some(59),
            dub: DubStatus::Subbed,
            ..core_model::EpisodeInfo::default()
        }],
        ..LoadDetails::default()
    };
    deliver_series(&bridge, details);

    let ((), play_logs) = log_capture::captured(|| {
        bridge.ui.invoke_play_episode(0);
    });
    assert!(
        play_logs.text.contains("opening selected episode"),
        "{play_logs:?}"
    );
    assert!(play_logs.text.contains("episode=Some(59)"), "{play_logs:?}");
    assert!(
        !play_logs.text.contains("ep-59-secret-payload"),
        "raw episode payload should be hashed via stable_key: {play_logs:?}"
    );

    bridge.ctx.session.borrow_mut().links = vec![core_model::PlayableLink {
        source: "SampleStream".into(),
        name: "SampleStream 1080p".into(),
        url: "https://cdn.video.test/ep59/index.m3u8?token=very_secret_query".into(),
        quality: 1080,
        link_type: "M3U8".into(),
        ..core_model::PlayableLink::default()
    }];
    let ((), start_logs) = log_capture::captured(|| {
        crate::bridge::stream_opening::start_selected(&bridge.ctx, &bridge.ui, 0);
    });
    bridge.ctx.session.borrow_mut().abandon_open();

    assert!(
        start_logs.text.contains("source=SampleStream"),
        "{start_logs:?}"
    );
    assert!(start_logs.text.contains("quality=1080"), "{start_logs:?}");
    assert!(
        start_logs.text.contains("cdn.video.test#"),
        "{start_logs:?}"
    );
    assert!(
        !start_logs.text.contains("very_secret_query"),
        "secret token leaked into start_selected log: {start_logs:?}"
    );
}

/// What background work has to say about the app itself says nothing about the video.
#[test]
fn news_about_the_app_is_not_said_over_a_video() {
    let bridge = TestBridge::new("app_news");
    let (ctx, ui) = (&bridge.ctx, &bridge.ui);
    ui.set_player_open(true);
    for event in [
        UiEvent::PendingPluginsLoaded {
            error: Some("1 plugin could not be loaded".into()),
        },
        UiEvent::ExtensionChanged {
            message: "Updated ExampleTube".into(),
            watch_repositories: false,
            update_notes: Vec::new(),
        },
        UiEvent::RepositoriesDiscovered {
            added: 2,
            repositories: Vec::new(),
        },
    ] {
        apply_event(ctx, ui, event);
        assert_eq!(ui.get_notice(), "");
        assert_ne!(ui.get_app_notice(), "", "it waits for the end of the video");
        ui.set_app_notice("".into());
    }
    apply_event(ctx, ui, UiEvent::Notice("Refresh failed: offline".into()));
    assert_eq!(ui.get_notice(), "Refresh failed: offline", "the video's");
    ctx.session.borrow().repository_discovery.stop();
}
