//! Settings > Audio & subtitles > "Find missing subtitles online", and the site's credit below it.

use slint::ComponentHandle;

use crate::{CloudStream, OnlineSubtitleSetting};

use super::bridge_context::BridgeContext;

/// The page the credit links to, as the site's terms ask.
const SITE_PAGE: &str = "https://thesubtitledb.org";

pub(crate) fn wire_online_subtitle_setting(ctx: &BridgeContext, ui: &CloudStream) {
    let setting = ui.global::<OnlineSubtitleSetting>();
    setting.set_enabled(finds_by_itself(ctx));
    let c = ctx.clone();
    setting.on_changed(move |on| {
        tracing::debug!(on, "looking for missing subtitles online switched");
        if let Err(error) = c.services.settings.set_find_subtitles_online(on) {
            tracing::warn!(%error, "could not save whether to find subtitles online");
        }
        if let Some(ui) = c.window() {
            ui.global::<OnlineSubtitleSetting>().set_enabled(on);
        }
    });
    setting.on_open_site(|| {
        if let Err(error) = open::that(SITE_PAGE) {
            tracing::warn!(%error, "could not open the subtitle site's page");
        }
    });
}

/// Whether missing subtitles are looked for without asking the viewer. Not when the setting cannot
/// be read: nothing is sent to another company unless it is sure that the viewer agrees.
pub(crate) fn finds_by_itself(ctx: &BridgeContext) -> bool {
    ctx.services
        .settings
        .find_subtitles_online()
        .unwrap_or_else(|error| {
            tracing::warn!(%error, "could not read whether to find subtitles online");
            false
        })
}
