//! Answers reaching the UI thread through `apply_event`, against a real (headless) window and
//! real services: a late title answer meeting the viewer's choice of language group.

use core_model::{DubStatus, LoadDetails};
use slint::ComponentHandle;

use super::apply_event;
use crate::bridge::details_page::details_page;
use crate::bridge::dub_picker::wire_dub_picker;
use crate::bridge::session::DetailsTarget;
use crate::bridge::test_bridge::TestBridge;
use crate::request_tickets::{RequestKind, Ticket};
use crate::ui_events::{DetailsPage, UiEvent};
use crate::DubChoice;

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
