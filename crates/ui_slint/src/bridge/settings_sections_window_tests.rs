//! Opening Settings at a category from elsewhere in the app, on a real (headless) window.

use std::cell::RefCell;
use std::rc::Rc;

use slint::ComponentHandle;

use super::{lists_extensions, open_settings_at, wire_settings_sections};
use crate::bridge::test_bridge::TestBridge;
use crate::{SettingsSection, SettingsView};

#[test]
fn open_settings_at_shows_the_category_and_ends_a_search() {
    let bridge = TestBridge::new("settings_open_at");
    wire_settings_sections(&bridge.ctx, &bridge.ui);
    let tabs = Rc::new(RefCell::new(Vec::new()));
    let seen = Rc::clone(&tabs);
    bridge
        .ui
        .on_select_tab(move |tab| seen.borrow_mut().push(tab));
    let view = bridge.ui.global::<SettingsView>();
    view.set_query("buffer".into());
    open_settings_at(&bridge.ui, SettingsSection::About, "debug-logs");
    assert_eq!(*tabs.borrow(), [4], "the Settings tab");
    assert_eq!(view.get_section(), SettingsSection::About);
    assert_eq!(view.get_pointed_row(), "debug-logs");
    assert_eq!(view.get_query(), "", "a search would hide the category");
}

#[test]
fn matches_is_answered_for_the_rows() {
    let bridge = TestBridge::new("settings_matches");
    wire_settings_sections(&bridge.ctx, &bridge.ui);
    let view = bridge.ui.global::<SettingsView>();
    assert!(view.invoke_matches("BUFF vid".into(), "Video buffer".into()));
    assert!(!view.invoke_matches("trailer".into(), "Video buffer".into()));
}

#[test]
fn the_catalog_is_read_once_for_both_extension_categories() {
    let bridge = TestBridge::new("settings_catalog_once");
    wire_settings_sections(&bridge.ctx, &bridge.ui);
    let view = bridge.ui.global::<SettingsView>();
    view.invoke_section_shown(SettingsSection::Plugins);
    assert!(bridge.ui.get_plugins_loading());
    bridge.ui.set_plugins_loading(false);
    view.invoke_section_shown(SettingsSection::Repositories);
    assert!(!bridge.ui.get_plugins_loading(), "nothing is read again");
    view.invoke_section_shown(SettingsSection::Storage);
    view.invoke_section_shown(SettingsSection::Repositories);
    assert!(bridge.ui.get_plugins_loading());
    assert!(!lists_extensions(SettingsSection::Storage));
}
