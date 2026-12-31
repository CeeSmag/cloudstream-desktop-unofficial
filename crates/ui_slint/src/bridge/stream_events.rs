//! Shows how the opening of a video goes, delivers ready subtitles, and starts the picked stream.

use playback_session::{CheckedOpen, LoadFocus, OpenProgress};
use player_api::PlaybackState;

use crate::check_text::{
    can_skip_check, check_detail, check_fraction, check_title, sources_loading_text,
};
use crate::playback_watch::SourceCheck;
use crate::ui_events::ReadySubtitleEvent;
use crate::CloudStream;

use super::bridge_context::BridgeContext;
use super::layer_lifecycle::on_layer4_enter;
use super::online_subtitle_panel::on_online_file_ready;
use super::player_exit::{
    arm_playback_plugin_parker, enter_playback_cloudflare_quiet, exit_player, release_unused_player,
};
use super::player_polling::sync_subtitles_indicator;
use super::session::resolve_selected_index;
use super::source_flaws::leave_flawed_source;
use super::source_picker::show_sources;
use super::stream_opening::start_selected;

pub(crate) fn show_open_progress(ctx: &BridgeContext, ui: &CloudStream, progress: OpenProgress) {
    let refreshing = {
        let mut session = ctx.session.borrow_mut();
        session.sources_searching = !progress.search_done;
        session.sources_refreshing
    };
    let detail = check_detail(&progress);
    ui.set_open_title(check_title(&progress).into());
    ui.set_open_status(detail.clone().into());
    ui.set_open_fraction(check_fraction(&progress));
    ui.set_can_skip_checks(can_skip_check(&progress));
    ui.set_sources_status(sources_loading_text(&progress, refreshing).into());
    let line = if detail.is_empty() {
        check_title(&progress).to_owned()
    } else {
        detail
    };
    ui.set_status_line(line.into());
    sync_subtitles_indicator(ctx, ui);
}

pub(crate) fn start_ready_stream(ctx: &BridgeContext, ui: &CloudStream, index: usize) {
    ctx.session.borrow_mut().selected = index;
    ui.set_player_open(true);
    ui.set_open_busy(false);
    on_layer4_enter(ctx, ui);
    start_selected(ctx, ui, index);
    let (settled, refreshing) = {
        let session = ctx.session.borrow();
        session.on_stream_ready_focus();
        (!session.sources_loading, session.sources_refreshing)
    };
    // Sites may still ask for a check until every source was looked for (`on_open_finished`).
    if settled && !refreshing {
        enter_playback_cloudflare_quiet(ctx);
    }
    if settled {
        arm_playback_plugin_parker(ctx);
    }
    sync_subtitles_indicator(ctx, ui);
}

pub(crate) fn show_open_update(ctx: &BridgeContext, ui: &CloudStream, open: CheckedOpen) {
    {
        let mut session = ctx.session.borrow_mut();
        let playing_url = session
            .links
            .get(session.selected)
            .map(|link| link.url.clone());
        session.links = open.links.iter().map(|(link, _)| link.clone()).collect();
        merge_provider_subtitles(&mut session.provider_subtitles, &open.subtitles);
        if let Some(delivery) = &session.subtitle_delivery {
            delivery.submit(&open.subtitles);
        }
        // Once playing, keep the playing source selected by URL (even when Refresh reorders links).
        if ui.get_player_open() {
            session.selected =
                resolve_selected_index(&session.links, playing_url.as_deref(), open.play_index);
        } else if let Some(index) = open.play_index {
            session.selected = index;
        }
        let mut published = session.player_failures.apply(open);
        published.subtitles.clone_from(&session.provider_subtitles);
        session.source_checks = checks_of(&published);
        session.live.publish(published);
    }
    show_sources(ctx);
    sync_subtitles_indicator(ctx, ui);
    if ui.get_player_open() {
        // This may be the first source that is better than a flawed one that plays.
        leave_flawed_source(ctx, ui);
    }
}

/// What is known about each source, for the fallback after a failure.
pub(crate) fn checks_of(open: &CheckedOpen) -> Vec<SourceCheck> {
    open.links
        .iter()
        .map(|(_, health)| SourceCheck::of(health.as_ref()))
        .collect()
}

/// Attaches a newly downloaded/normalized local subtitle file to the active stream (or keeps it
/// ready for when playback starts / switches source).
pub(crate) fn on_subtitle_ready(ctx: &BridgeContext, ui: &CloudStream, ready: ReadySubtitleEvent) {
    let added = {
        let mut session = ctx.session.borrow_mut();
        session
            .delivered_subtitle_urls
            .insert(ready.remote_url.clone());
        let duplicate = session
            .ready_subtitles
            .iter()
            .any(|known| known.url == ready.track.url);
        let added = if duplicate {
            None
        } else {
            session.ready_subtitles.push(ready.track.clone());
            Some(ready.track.clone())
        };
        session.on_subtitle_ready_focus();
        added
    };
    if let Some(track) = added {
        if ui.get_player_open() {
            if let Some(playback) = &ctx.services.playback {
                playback.add_subtitles(&[track]);
            }
        }
    }
    on_online_file_ready(ctx, &ready);
    sync_subtitles_indicator(ctx, ui);
}

/// Marks the background open or refresh pass complete and closes subtitle discovery.
pub(crate) fn on_open_finished(ctx: &BridgeContext, ui: &CloudStream) {
    ctx.session.borrow_mut().on_open_finished_cleanup();
    ui.set_sources_loading(false);
    ui.set_sources_status("".into());
    sync_focus_ui(ui, LoadFocus::Auto);
    sync_subtitles_indicator(ctx, ui);
    if ui.get_player_open() {
        enter_playback_cloudflare_quiet(ctx);
        arm_playback_plugin_parker(ctx);
    }
}

/// No stream was found. When it was the next episode and the one before is over, there is nothing
/// left to show and the player closes; one that still plays goes on.
pub(crate) fn on_open_failed(ctx: &BridgeContext, ui: &CloudStream, error: String) {
    on_open_finished(ctx, ui);
    ui.set_open_busy(false);
    release_unused_player(ctx, ui);
    let was_opening = std::mem::take(&mut ctx.session.borrow_mut().is_opening);
    let playback = ctx.services.playback.as_ref();
    let is_over = playback.is_some_and(|playback| {
        let state = playback.status().state;
        !matches!(state, PlaybackState::Playing | PlaybackState::Paused)
    });
    if was_opening && is_over && ui.get_player_open() {
        exit_player(ctx, ui, Some(error));
    } else {
        ui.set_notice(error.into());
    }
}

/// Toggles manual Sources focus from the Sources panel's `Focus` button.
pub(crate) fn toggle_focus_sources(ctx: &BridgeContext, ui: &CloudStream) {
    let next = ctx.session.borrow().load_focus.toggle_sources();
    ctx.session
        .borrow_mut()
        .apply_load_focus(next, ui.get_player_open());
    sync_focus_ui(ui, next);
}

/// Toggles manual Subtitles focus from the Subtitles panel's `Focus` button.
pub(crate) fn toggle_focus_subtitles(ctx: &BridgeContext, ui: &CloudStream) {
    let next = ctx.session.borrow().load_focus.toggle_subtitles();
    ctx.session
        .borrow_mut()
        .apply_load_focus(next, ui.get_player_open());
    sync_focus_ui(ui, next);
}

pub(crate) fn sync_focus_ui(ui: &CloudStream, focus: LoadFocus) {
    ui.set_focus_sources(focus == LoadFocus::Sources);
    ui.set_focus_subtitles(focus == LoadFocus::Subtitles);
}

fn merge_provider_subtitles(
    known: &mut Vec<core_model::SubtitleTrack>,
    incoming: &[core_model::SubtitleTrack],
) {
    for track in incoming {
        if !known.iter().any(|existing| existing.url == track.url) {
            known.push(track.clone());
        }
    }
}

#[cfg(test)]
mod tests {
    use core_model::{PlayableLink, SubtitleTrack};

    use super::*;

    fn link(url: &str) -> PlayableLink {
        PlayableLink {
            url: url.to_owned(),
            ..PlayableLink::default()
        }
    }

    fn sub(lang: &str, url: &str) -> SubtitleTrack {
        SubtitleTrack {
            lang: lang.to_owned(),
            url: url.to_owned(),
            headers: None,
        }
    }

    #[test]
    fn resolve_selected_index_follows_playing_url_across_reordered_refresh() {
        let links = [link("https://a"), link("https://b"), link("https://c")];
        assert_eq!(
            resolve_selected_index(&links, Some("https://b"), Some(0)),
            1
        );
        assert_eq!(
            resolve_selected_index(&links, Some("https://gone"), Some(2)),
            2
        );
        assert_eq!(
            resolve_selected_index(&links, Some("https://gone"), Some(99)),
            0
        );
    }

    #[test]
    fn merge_provider_subtitles_preserves_existing_and_deduplicates_on_refresh() {
        let mut known = vec![sub("English", "https://s/en.vtt")];
        merge_provider_subtitles(&mut known, &[]);
        assert_eq!(
            known.len(),
            1,
            "empty refresh batch must not wipe known subs"
        );
        merge_provider_subtitles(
            &mut known,
            &[
                sub("English", "https://s/en.vtt"),
                sub("Arabic", "https://s/ar.vtt"),
            ],
        );
        let urls: Vec<&str> = known.iter().map(|t| t.url.as_str()).collect();
        assert_eq!(urls, ["https://s/en.vtt", "https://s/ar.vtt"]);
    }
}
