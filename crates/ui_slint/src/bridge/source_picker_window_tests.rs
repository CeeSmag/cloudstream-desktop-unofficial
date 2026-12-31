//! Picking a source while the open video's sources are still being checked, on a real (headless)
//! window. Check results arrive every few hundred milliseconds and re-sort the menu, so a click
//! often spans an update: before the fix the update replaced the whole list, the pressed row was
//! rebuilt and the click was lost ("I have to click several times before it switches").

use std::cell::RefCell;
use std::rc::Rc;

use app_services::{Decoding, LinkHealth};
use core_model::PlayableLink;
use playback_session::CheckedOpen;
use slint::platform::{PointerEventButton, WindowEvent};
use slint::{ComponentHandle, LogicalPosition, Model};

use super::show_sources;
use crate::bridge::test_bridge::TestBridge;

/// Middle of the Sources panel (432 px wide, 32 px from the right of the 1280 px window).
const PANEL_X: f32 = 1032.0;

fn link(name: &str) -> PlayableLink {
    PlayableLink {
        source: name.to_owned(),
        name: name.to_owned(),
        url: format!("https://{}.test/video.mp4", name.to_ascii_lowercase()),
        quality: 1080,
        link_type: "VIDEO".to_owned(),
        ..PlayableLink::default()
    }
}

fn working(size: u64) -> Option<LinkHealth> {
    Some(LinkHealth::Working {
        size_bytes: Some(size),
        subtitles: Vec::new(),
        seek: app_services::SeekSupport::Seekable,
        decoding: Decoding::default(),
        flaw: None,
    })
}

/// Publishes the open video's sources, as an open update does, and redraws the menu.
fn publish(bridge: &TestBridge, links: Vec<(PlayableLink, Option<LinkHealth>)>) {
    {
        let mut session = bridge.ctx.session.borrow_mut();
        session.links = links.iter().map(|(link, _)| link.clone()).collect();
        session.live.publish(CheckedOpen {
            links,
            play_index: Some(0),
            subtitles: Vec::new(),
        });
    }
    show_sources(&bridge.ctx);
}

fn labels(bridge: &TestBridge) -> Vec<String> {
    bridge
        .ui
        .get_sources()
        .iter()
        .map(|row| row.label.to_string())
        .collect()
}

fn open_menu(bridge: &TestBridge) -> Rc<RefCell<Vec<i32>>> {
    let picked = Rc::new(RefCell::new(Vec::new()));
    let record = Rc::clone(&picked);
    bridge
        .ui
        .on_select_source(move |index| record.borrow_mut().push(index));
    bridge.ui.set_starting(false);
    bridge.ui.set_player_open(true);
    bridge.ui.set_show_sources(true);
    picked
}

fn press(bridge: &TestBridge, y: f32) {
    bridge
        .ui
        .window()
        .dispatch_event(WindowEvent::PointerPressed {
            position: LogicalPosition::new(PANEL_X, y),
            button: PointerEventButton::Left,
        });
}

fn release(bridge: &TestBridge, y: f32) {
    bridge
        .ui
        .window()
        .dispatch_event(WindowEvent::PointerReleased {
            position: LogicalPosition::new(PANEL_X, y),
            button: PointerEventButton::Left,
        });
}

/// The height of the menu's first row: clicks down the panel until one picks a source.
fn first_row_y(bridge: &TestBridge, picked: &RefCell<Vec<i32>>) -> f32 {
    let mut y = 80.0;
    while y < 700.0 {
        press(bridge, y);
        release(bridge, y);
        bridge.ui.set_show_sources(true);
        if !picked.borrow().is_empty() {
            picked.borrow_mut().clear();
            return y;
        }
        y += 6.0;
    }
    panic!("no source row in the Sources panel");
}

#[test]
fn a_check_result_updates_the_menu_in_place() {
    let bridge = TestBridge::new("sources_in_place");
    publish(&bridge, vec![(link("Alpha"), None), (link("Beta"), None)]);
    let before = bridge.ui.get_sources();
    publish(
        &bridge,
        vec![
            (link("Alpha"), None),
            (link("Beta"), working(2_000_000_000)),
        ],
    );
    assert!(
        bridge.ui.get_sources() == before,
        "the same list, so the rows on screen are kept"
    );
    assert_eq!(labels(&bridge).len(), 2);
    assert_ne!(
        labels(&bridge),
        ["Alpha", "Beta"].map(|name| link(name).name),
        "the checked source moved up"
    );
    publish(&bridge, vec![(link("Alpha"), None)]);
    assert_eq!(bridge.ui.get_sources().row_count(), 1, "rows also go away");
}

/// The pressed row now shows another source (a check result re-sorted the menu between press
/// and release): the click still plays the source the viewer pressed.
#[test]
fn a_click_across_a_check_result_plays_the_pressed_source() {
    let bridge = TestBridge::new("sources_click_across_update");
    let picked = open_menu(&bridge);
    publish(&bridge, vec![(link("Alpha"), None), (link("Beta"), None)]);
    let y = first_row_y(&bridge, &picked);
    let pressed = bridge
        .ui
        .get_sources()
        .row_data(0)
        .expect("first row")
        .index;
    let other = 1 - pressed;
    press(&bridge, y);
    let mut links = vec![(link("Alpha"), None), (link("Beta"), None)];
    if let Some(entry) = usize::try_from(other).ok().and_then(|at| links.get_mut(at)) {
        entry.1 = working(2_000_000_000);
    }
    publish(&bridge, links);
    assert_eq!(
        bridge
            .ui
            .get_sources()
            .row_data(0)
            .expect("first row")
            .index,
        other,
        "the update moved the other source under the pointer"
    );
    release(&bridge, y);
    assert_eq!(*picked.borrow(), [pressed], "one click, the pressed source");
}
