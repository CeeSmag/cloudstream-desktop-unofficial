//! The plugin-update notice and buttons (`docs/PLUGIN_UPDATES.md`): the top-bar notice opens
//! Settings > Plugins with the outdated plugins first; Update / Update all run the
//! updates.

use slint::ComponentHandle;

use crate::{CloudStream, PluginList, PluginUpdates, SettingsSection};

use super::bridge_context::BridgeContext;
use super::extension_changes::{revert_plugin, update_all_plugins, update_plugin};
use super::settings_sections::open_settings_at;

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

/// Settings > Plugins, at its top: the outdated plugins come first there.
pub(crate) fn open_installed_plugins(ui: &CloudStream) {
    tracing::debug!(
        outdated = ui.global::<PluginUpdates>().get_count(),
        "plugin update notice pressed"
    );
    let list = ui.global::<PluginList>();
    if !list.get_search().is_empty() {
        // A search of before could hide the very plugins the notice is about.
        list.set_search("".into());
        list.invoke_changed();
    }
    open_settings_at(ui, SettingsSection::Plugins, "");
}
