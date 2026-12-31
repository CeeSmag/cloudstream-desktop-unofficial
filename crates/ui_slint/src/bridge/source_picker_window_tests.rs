//! Picking a source while the open video's sources are still being checked, on a real (headless)
//! window. Check results arrive every few hundred milliseconds and re-sort the menu, so a click
//! often spans an update: before the fix the update replaced the whole list, the pressed row was
//! rebuilt and the click was lost ("I have to click several times before it switches").

use std::cell::RefCell;
use std::rc::Rc;

use app_services::{Decoding, LinkHealth, PreferredResolution};
use core_model::PlayableLink;
use playback_session::CheckedOpen;
use slint::platform::{PointerEventButton, WindowEvent};
use slint::{ComponentHandle, LogicalPosition, Model};

use super::{show_sources, wire_source_picker};
use crate::bridge::test_bridge::TestBridge;
use crate::source_menu::SourceFilter;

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

/// The pressed row now shows another source (the one pressed turned out broken between press and
/// release and left the menu): the click still means the source the viewer pressed.
#[test]
fn a_click_across_a_check_result_plays_the_pressed_source() {
    let bridge = TestBridge::new("sources_click_across_update");
    let picked = open_menu(&bridge);
    let links = |beta| {
        vec![
            (link("Alpha"), working(1_000_000_000)), // plays, so it is always listed
            (link("Beta"), beta),
            (link("Gamma"), working(2_000_000_000)),
        ]
    };
    publish(&bridge, links(working(3_000_000_000)));
    let y = first_row_y(&bridge, &picked);
    assert_eq!(order(&bridge), [1, 2, 0]);
    press(&bridge, y);
    publish(&bridge, links(Some(LinkHealth::Broken("404".into()))));
    assert_eq!(order(&bridge), [2, 0], "Gamma is under the pointer now");
    release(&bridge, y);
    assert_eq!(*picked.borrow(), [1], "one click, the pressed source");
}

/// The places in the open list of the rows, from top to bottom.
fn order(bridge: &TestBridge) -> Vec<i32> {
    let rows = bridge.ui.get_sources();
    rows.iter().map(|row| row.index).collect()
}

/// `qualities` of sources that each are larger than the one before.
fn sized(qualities: &[i32]) -> Vec<(PlayableLink, Option<LinkHealth>)> {
    let sizes = (1_u64..).map(|size| working(size * 1_000_000_000));
    let links = qualities.iter().enumerate().map(|(at, quality)| {
        let mut link = link(&format!("Source{at}"));
        link.quality = *quality;
        link
    });
    links.zip(sizes).collect()
}

fn toggles_on(bridge: &TestBridge) -> Vec<bool> {
    let info = bridge.ui.get_source_info();
    info.tiers.iter().map(|chip| chip.on).collect()
}

/// Opens the menu as the Sources button does: the rows first, then the panel.
fn open_with_button(bridge: &TestBridge) {
    bridge.ui.set_show_sources(false);
    show_sources(&bridge.ctx);
    bridge.ui.set_show_sources(true);
    bridge.draw();
}

#[test]
fn the_menu_opens_with_all_sources_when_none_has_the_preferred_resolution() {
    let bridge = TestBridge::new("sources_preferred_missing");
    open_menu(&bridge);
    wire_source_picker(&bridge.ctx, &bridge.ui);
    bridge.ctx.session.borrow_mut().source_filter =
        SourceFilter::for_preferred(PreferredResolution::Uhd);
    publish(&bridge, sized(&[1080, 720]));
    open_with_button(&bridge);
    let info = bridge.ui.get_source_info();
    assert_eq!(order(&bridge), [1, 0]);
    assert_eq!((info.resolution_shown, info.total), (2, 2));
    assert_eq!(
        info.resolution_note,
        "No 2160p source found. The others are shown."
    );
    assert_eq!(toggles_on(&bridge), [false, false]);

    // One arrives while the menu is open: it joins the list, nothing goes away.
    publish(&bridge, sized(&[1080, 720, 2160]));
    assert_eq!(order(&bridge), [2, 1, 0]);

    // Opened again, the preference holds; pressed off by the viewer, all are shown for good.
    open_with_button(&bridge);
    assert_eq!(order(&bridge), [2]);
    assert_eq!(toggles_on(&bridge), [false, true]);
    bridge.ui.invoke_toggle_source_tier(1);
    open_with_button(&bridge);
    assert_eq!(order(&bridge), [2, 1, 0]);
    assert_eq!(bridge.ui.get_source_info().resolution_note, "");
}

#[test]
fn rows_under_the_pointer_keep_their_places_while_sources_arrive() {
    let bridge = TestBridge::new("sources_pointer_on_list");
    let picked = open_menu(&bridge);
    publish(&bridge, sized(&[1080, 1080]));
    let y = first_row_y(&bridge, &picked);
    let point_at = |x: f32| {
        let position = LogicalPosition::new(x, y);
        let window = bridge.ui.window();
        window.dispatch_event(WindowEvent::PointerMoved { position });
        bridge.draw();
    };
    point_at(PANEL_X);
    assert_eq!(order(&bridge), [1, 0]);
    publish(&bridge, sized(&[1080, 1080, 1080, 1080]));
    assert_eq!(order(&bridge), [1, 0, 3, 2], "new ones below, best first");

    point_at(200.0); // over the video
    publish(&bridge, sized(&[1080, 1080, 1080, 1080]));
    assert_eq!(order(&bridge), [3, 2, 1, 0], "best first again");

    // Closed under the pointer, opened again: nothing is held back.
    point_at(PANEL_X);
    open_with_button(&bridge);
    publish(&bridge, sized(&[1080, 1080, 1080, 1080, 1080]));
    assert_eq!(order(&bridge), [4, 3, 2, 1, 0]);
}
