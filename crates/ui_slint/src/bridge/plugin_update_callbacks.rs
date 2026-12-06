//! The plugin-update notice and buttons (`docs/PLUGIN_UPDATES.md`): the top-bar notice opens
//! Settings > Extensions > Plugins with the outdated plugins first; Update / Update all run the
//! updates.

use slint::ComponentHandle;

use crate::{CloudStream, PluginUpdates};

use super::bridge_context::BridgeContext;
use super::extension_changes::{revert_plugin, update_all_plugins, update_plugin};

/// The Settings tab's index in the top bar.
const SETTINGS_TAB: i32 = 4;
/// The Extensions page of Settings.
const EXTENSIONS_PAGE: i32 = 2;
/// The Plugins tab of Extensions.
const PLUGINS_TAB: i32 = 1;

pub(crate) fn wire_plugin_updates(ctx: &BridgeContext, ui: &CloudStream) {
    let updates = ui.global::<PluginUpdates>();
    let c = ctx.clone();
    updates.on_open(move || {
        if let Some(ui) = c.window() {
            open_installed_plugins(&ui);
        }
    });
    let c = ctx.clone();
    updates.on_update(move |file| update_plugin(&c, &file));
    let c = ctx.clone();
    updates.on_update_all(move || update_all_plugins(&c));
    let c = ctx.clone();
    updates.on_revert(move |file| revert_plugin(&c, &file));
}

/// Settings > Extensions > Plugins, scrolled to the installed plugins (outdated ones first).
pub(crate) fn open_installed_plugins(ui: &CloudStream) {
    tracing::debug!(
        outdated = ui.global::<PluginUpdates>().get_count(),
        "plugin update notice pressed"
    );
    ui.set_settings_page_index(EXTENSIONS_PAGE);
    ui.set_extensions_tab(PLUGINS_TAB);
    ui.invoke_select_tab(SETTINGS_TAB);
    let updates = ui.global::<PluginUpdates>();
    updates.set_reveal_request(updates.get_reveal_request().wrapping_add(1));
}
