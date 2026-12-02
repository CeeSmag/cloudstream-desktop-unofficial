//! Acts on a failed or finished stream: next source, next episode, or close the player.

use app_services::PlaybackItem;
use player_api::PlaybackState;

use crate::playback_watch::{mark_selected_broken, WatchAction, WatchInput};
use crate::CloudStream;

use super::artwork_suspend::resume_active_screen_artwork;
use super::bridge_context::BridgeContext;
use super::catalog_events::show_continue_watching;
use super::details_callbacks::play_episode;
use super::player_callbacks::report;
use super::seek_source_preference::allows_from_start;
use super::source_picker::show_sources;
use super::stream_events::sync_focus_ui;
use super::stream_opening::{begin_open, switch_source};

/// Lets [`crate::playback_watch::PlaybackWatch`] decide on `state`, then does it.
pub(crate) fn react_to_status(ctx: &BridgeContext, ui: &CloudStream, state: &PlaybackState) {
    let action = {
        let mut session = ctx.session.borrow_mut();
        let has_next_episode = session
            .target
            .as_ref()
            .is_some_and(|item| item.next_episode.is_some());
        let sources = session.source_checks.clone();
        let input = WatchInput {
            state,
            selected: session.selected,
            sources: &sources,
            autoplay: ctx.services.settings.autoplay_next().unwrap_or(true),
            has_next_episode,
            allow_from_start: allows_from_start(ctx),
        };
        session.watch.on_status(&input)
    };
    match action {
        WatchAction::Nothing => {}
        WatchAction::TrySource(index) => fallback_to_source(ctx, ui, index),
        WatchAction::PlayNextEpisode => play_next_episode(ctx),
        WatchAction::ClosePlayer => close_after_end(ctx, ui, None),
        WatchAction::GiveUp(reason) => close_after_end(ctx, ui, Some(reason)),
    }
}

fn fallback_to_source(ctx: &BridgeContext, ui: &CloudStream, index: usize) {
    tracing::warn!(index, "the playing source failed; trying the next one");
    ui.set_notice("This source stopped working — trying the next one…".into());
    let next_focus = {
        let mut session = ctx.session.borrow_mut();
        let selected = session.selected;
        mark_selected_broken(&mut session.source_checks, selected);
        if let Some(url) = session.links.get(selected).map(|link| link.url.clone()) {
            session.player_failures.record(&url);
        }
        session.on_playback_failed_focus()
    };
    sync_focus_ui(ui, next_focus);
    switch_source(ctx, index);
    show_sources(ctx);
}

fn close_after_end(ctx: &BridgeContext, ui: &CloudStream, reason: Option<String>) {
    ctx.session.borrow_mut().abandon_open();
    super::source_persist::persist_playing_sources(ctx);
    if let Some(playback) = &ctx.services.playback {
        report("stop", playback.stop());
    }
    super::player_polling::clear_video_frame(ctx, ui);
    ui.set_show_sources(false);
    ui.set_sources_loading(false);
    ui.set_sources_status("".into());
    ui.set_subtitles_loading(false);
    ui.set_subtitles_status("".into());
    ui.set_focus_sources(false);
    ui.set_focus_subtitles(false);
    ui.set_player_open_panel(0);
    ui.set_player_open(false);
    show_continue_watching(ctx, ui);
    resume_active_screen_artwork(ctx, ui);
    if let Some(reason) = reason {
        tracing::warn!(%reason, "playback gave up");
        ui.set_notice(reason.into());
    }
}

/// Opens the episode after the one that ended: from the title page when it still lists it.
pub(crate) fn play_next_episode(ctx: &BridgeContext) {
    let (target, index) = {
        let session = ctx.session.borrow();
        let Some(target) = session.target.clone() else {
            return;
        };
        let next_key = target
            .next_episode
            .as_ref()
            .map(|next| next.media_key.clone());
        let index =
            next_key.and_then(|key| session.episodes.iter().position(|row| row.data == key));
        (target, index)
    };
    tracing::info!("the episode ended; playing the next one");
    match index {
        Some(index) => play_episode(ctx, index),
        None => {
            if let Some(item) = next_item(&target) {
                let data = item.media_key.clone();
                let shown = item.title.clone();
                begin_open(ctx, item, data, &shown);
            }
        }
    }
}

/// The next episode when the title page is gone (no further episode is known after it).
fn next_item(current: &PlaybackItem) -> Option<PlaybackItem> {
    let next = current.next_episode.clone()?;
    Some(PlaybackItem {
        media_key: next.media_key,
        season: next.season,
        episode: next.episode,
        next_episode: None,
        ..current.clone()
    })
}

#[cfg(test)]
#[path = "playback_reactions_window_tests.rs"]
mod window_tests;
