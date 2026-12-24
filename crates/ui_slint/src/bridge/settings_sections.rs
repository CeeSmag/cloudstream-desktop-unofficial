//! Which category of Settings is on screen, and what depends on it: the plugin and repository lists
//! are read when one of the two opens, their icons are kept only while they show.

use std::cell::Cell;

use slint::ComponentHandle;

use crate::settings_search::matches;
use crate::{CloudStream, SettingsSection, SettingsView};

use super::bridge_context::BridgeContext;
use super::extension_catalog::load_extensions_catalog;
use super::surface_registry::reconcile_all_surfaces;

/// The Settings tab's index in the left rail.
const SETTINGS_TAB: i32 = 4;

pub(crate) fn wire_settings_sections(ctx: &BridgeContext, ui: &CloudStream) {
    let view = ui.global::<SettingsView>();
    view.on_matches(|query, text| matches(&query, &text));
    let c = ctx.clone();
    let last = Cell::new(view.get_section());
    view.on_section_shown(move |section| {
        reconcile_all_surfaces(&c);
        // Plugins and Repositories show one catalog: going between them reads nothing again.
        let before = last.replace(section);
        if lists_extensions(section) && !lists_extensions(before) {
            load_extensions_catalog(&c);
        }
    });
}

/// Whether the category shows what the repositories offer.
pub(crate) fn lists_extensions(section: SettingsSection) -> bool {
    matches!(
        section,
        SettingsSection::Plugins | SettingsSection::Repositories
    )
}

/// Opens Settings at `section`; `row` is the `key` of the setting to point out, or empty.
pub(crate) fn open_settings_at(ui: &CloudStream, section: SettingsSection, row: &str) {
    ui.global::<SettingsView>().invoke_show(section, row.into());
    ui.invoke_select_tab(SETTINGS_TAB);
}

#[cfg(test)]
#[path = "settings_sections_window_tests.rs"]
mod window_tests;
