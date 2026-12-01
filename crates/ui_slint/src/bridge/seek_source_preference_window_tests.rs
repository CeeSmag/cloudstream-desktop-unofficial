//! The switch for sources that can't skip ahead and the notice that opens it, on a real (headless)
//! window with real settings.

use slint::ComponentHandle;

use super::{policy_for, seek_policy, wire_seek_source_preference};
use crate::bridge::test_bridge::TestBridge;
use crate::SkipAheadSources;
use playback_session::SeekPolicy;

#[test]
fn policy_for_follows_the_switch() {
    assert_eq!(policy_for(true), SeekPolicy::AllowFromStartOnly);
    assert_eq!(policy_for(false), SeekPolicy::SeekableOnly);
}

#[test]
fn turning_the_switch_off_is_saved_shown_and_used_by_the_next_open() {
    let bridge = TestBridge::new("skip_ahead_switch");
    wire_seek_source_preference(&bridge.ctx, &bridge.ui);
    let sources = bridge.ui.global::<SkipAheadSources>();
    assert!(sources.get_allowed(), "on by default");
    sources.invoke_changed(false);
    assert!(!sources.get_allowed());
    assert!(!bridge
        .ctx
        .services
        .settings
        .allow_from_start_sources()
        .expect("read"));
    assert_eq!(seek_policy(&bridge.ctx), SeekPolicy::SeekableOnly);
}

#[test]
fn the_notice_opens_settings_preferences_with_the_switch_highlighted() {
    let bridge = TestBridge::new("skip_ahead_notice");
    wire_seek_source_preference(&bridge.ctx, &bridge.ui);
    let tabs = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let seen = std::rc::Rc::clone(&tabs);
    bridge
        .ui
        .on_select_tab(move |tab| seen.borrow_mut().push(tab));
    let sources = bridge.ui.global::<SkipAheadSources>();
    let before = sources.get_reveal_request();
    sources.invoke_open_setting();
    assert_eq!(*tabs.borrow(), [4], "the Settings tab");
    assert_eq!(bridge.ui.get_settings_page_index(), 1, "Preferences");
    assert_eq!(sources.get_reveal_request(), before.wrapping_add(1));
    assert!(sources.get_highlight());
}
