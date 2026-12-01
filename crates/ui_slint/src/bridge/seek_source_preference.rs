//! Settings > Preferences > "Sources that can't skip ahead": whether the open and the Sources menu
//! use streams whose host sends them only from their start, and the title page's notice while
//! they are off, which opens the setting.

use playback_session::SeekPolicy;
use slint::ComponentHandle;

use crate::{CloudStream, SkipAheadSources};

use super::bridge_context::BridgeContext;
use super::source_picker::show_sources;

/// The Settings tab's index in the top bar.
const SETTINGS_TAB: i32 = 4;
/// The Preferences page of Settings, whose Playback card holds the switch.
const PREFERENCES_PAGE: i32 = 1;

pub(crate) fn wire_seek_source_preference(ctx: &BridgeContext, ui: &CloudStream) {
    let sources = ui.global::<SkipAheadSources>();
    sources.set_allowed(allows_from_start(ctx));
    let c = ctx.clone();
    sources.on_changed(move |allowed| set_allowed(&c, allowed));
    let c = ctx.clone();
    sources.on_open_setting(move || {
        if let Some(ui) = c.window() {
            open_seek_setting(&ui);
        }
    });
}

/// Whether streams that can't skip ahead may be offered and played; on when the setting can't be
/// read, as before the setting existed.
pub(crate) fn allows_from_start(ctx: &BridgeContext) -> bool {
    ctx.services
        .settings
        .allow_from_start_sources()
        .unwrap_or_else(|error| {
            tracing::warn!(%error, "could not read the setting for sources that can't skip ahead");
            true
        })
}

/// The open's policy from the setting.
pub(crate) fn seek_policy(ctx: &BridgeContext) -> SeekPolicy {
    policy_for(allows_from_start(ctx))
}

fn policy_for(allowed: bool) -> SeekPolicy {
    if allowed {
        SeekPolicy::AllowFromStartOnly
    } else {
        SeekPolicy::SeekableOnly
    }
}

/// Saves the switch; the Sources menu follows at once, an open already running keeps its rule.
fn set_allowed(ctx: &BridgeContext, allowed: bool) {
    tracing::debug!(allowed, "sources that can't skip ahead switched");
    if let Err(error) = ctx.services.settings.set_allow_from_start_sources(allowed) {
        tracing::warn!(%error, "could not save the setting for sources that can't skip ahead");
    }
    if let Some(ui) = ctx.window() {
        ui.global::<SkipAheadSources>().set_allowed(allowed);
    }
    show_sources(ctx);
}

/// Settings > Preferences, scrolled to the Playback card with the switch highlighted. Leaving the
/// title page stops a source search still running, as any other tab does.
pub(crate) fn open_seek_setting(ui: &CloudStream) {
    tracing::debug!("the notice about sources that can't skip ahead was pressed");
    ui.set_settings_page_index(PREFERENCES_PAGE);
    ui.invoke_select_tab(SETTINGS_TAB);
    let sources = ui.global::<SkipAheadSources>();
    sources.set_reveal_request(sources.get_reveal_request().wrapping_add(1));
    sources.set_highlight(true);
}

#[cfg(test)]
#[path = "seek_source_preference_window_tests.rs"]
mod window_tests;
