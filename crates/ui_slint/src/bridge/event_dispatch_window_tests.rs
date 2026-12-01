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
