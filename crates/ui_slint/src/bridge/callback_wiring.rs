//! Connects every Slint callback to its handler.

use crate::home_scroll::wire_home_scroll;
use crate::CloudStream;

use super::bridge_context::BridgeContext;
use super::browse_filter_callbacks::wire_browse_filters;
use super::catalog_callbacks::wire_catalog;
use super::channel_zapping::wire_zapping;
use super::check_card::wire_check_card;
use super::cloudflare_callbacks::wire_cloudflare;
use super::debug_logging::wire_debug_logging;
use super::details_callbacks::wire_details;
use super::extension_settings_callbacks::wire_extension_settings;
use super::focus_navigation::wire_navigation;
use super::home_callbacks::wire_home;
use super::home_expanded::wire_home_expanded;
use super::home_preview::wire_home_preview;
use super::library_actions::wire_library_actions;
use super::live_guide_callbacks::wire_live_guide;
use super::performance_callbacks::wire_performance_settings;
use super::player_callbacks::wire_player;
use super::player_timeline::wire_timeline;
use super::player_track_callbacks::wire_player_tracks;
use super::plugin_list::wire_plugin_list;
use super::plugin_settings_dialog::wire_plugin_settings_dialog;
use super::plugin_settings_surface::wire_plugin_settings_surface;
use super::plugin_update_callbacks::wire_plugin_updates;
use super::preference_callbacks::wire_preferences;
use super::repo_list::wire_repo_list;
use super::security_dialog::wire_security_dialog;
use super::seek_source_preference::wire_seek_source_preference;
use super::settings_sections::wire_settings_sections;
use super::smoother_switch::wire_smoother_switch;
use super::source_picker::wire_source_picker;
use super::start_over_confirm::wire_start_over_confirm;
use super::storage_settings_callbacks::wire_storage_settings;
use super::update_callbacks::wire_updates;
use super::viewport_hydration::wire_viewport_events;
use super::webview_dialog::wire_webview_dialog;

/// Wires every callback of the window.
pub(crate) fn wire_callbacks(ctx: &BridgeContext, ui: &CloudStream) {
    wire_home(ctx, ui);
    wire_home_expanded(ctx, ui);
    wire_home_preview(ctx, ui);
    wire_home_scroll(ui);
    wire_live_guide(ctx, ui);
    wire_library_actions(ctx, ui);
    wire_catalog(ctx, ui);
    wire_browse_filters(ctx, ui);
    wire_details(ctx, ui);
    wire_player(ctx, ui);
    wire_zapping(ctx, ui);
    wire_player_tracks(ctx, ui);
    wire_timeline(ctx, ui);
    wire_smoother_switch(ctx, ui);
    wire_source_picker(ctx, ui);
    wire_settings_sections(ctx, ui);
    wire_seek_source_preference(ctx, ui);
    wire_start_over_confirm(ctx, ui);
    wire_preferences(ctx, ui);
    wire_debug_logging(ctx, ui);
    wire_storage_settings(ctx, ui);
    wire_performance_settings(ctx, ui);
    wire_extension_settings(ctx, ui);
    wire_security_dialog(ctx, ui);
    wire_webview_dialog(ctx, ui);
    wire_plugin_settings_dialog(ctx, ui);
    wire_plugin_settings_surface(ctx, ui);
    wire_repo_list(ctx, ui);
    wire_plugin_list(ctx, ui);
    wire_plugin_updates(ctx, ui);
    wire_updates(ctx, ui);
    wire_cloudflare(ctx, ui);
    wire_check_card(ctx, ui);
    wire_viewport_events(ctx, ui);
    wire_navigation(ctx, ui);
}
