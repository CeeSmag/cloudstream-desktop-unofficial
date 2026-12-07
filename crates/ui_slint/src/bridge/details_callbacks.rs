//! The title page: play, resume, episodes, seasons, close.

use app_services::{is_live_media, NextEpisode, PlaybackItem, PlaybackKind};
use core_model::Bookmark;

use crate::episode_facts::{is_episode_upcoming, upcoming_notice};
use crate::episode_groups::{
    first_playable_episode_in_season, season_for_label, MACRO_CHUNK_COUNT,
};
use crate::episode_identity::{
    find_episode_index, find_exact_episode_index, find_exact_group, find_resume_group, ResumeTarget,
};
use crate::layer_stack::MainTab;
use crate::ui_events::EpisodeRow;
use crate::{CloudStream, HomeLayout};

use super::bridge_context::BridgeContext;
use super::catalog_events::{refresh_continue_watching_data, show_library};
use super::details_lifecycle::teardown_details;
use super::details_view::show_episode_list;
use super::dub_picker::{switch_to_dub, wire_dub_picker};
use super::focus_navigation::restore_focus;
use super::home_callbacks::row;
use super::layer_lifecycle::is_tab_foreground;
use super::session::DetailsTarget;
use super::stream_opening::begin_open;
use super::title_extras_view::wire_title_extras;
use super::trailer_playback::wire_trailer;
use super::viewport_hydration::on_details_closed;

pub(crate) fn wire_details(ctx: &BridgeContext, ui: &CloudStream) {
    let c = ctx.clone();
    ui.on_play_details(move || play_details(&c));
    let c = ctx.clone();
    ui.on_resume_details(move || resume_details(&c));
    let c = ctx.clone();
    ui.on_play_episode(move |index| play_episode(&c, row(index)));
    let c = ctx.clone();
    ui.on_close_details(move || close_details(&c));
    let c = ctx.clone();
    ui.on_toggle_bookmark(move || toggle_bookmark(&c));
    let c = ctx.clone();
    ui.on_skip_checks(move || {
        tracing::debug!("viewer skipped remaining stream checks");
        c.session.borrow().control.skip_checks();
    });
    wire_episode_controls(ctx, ui);
    wire_dub_picker(ctx, ui);
    wire_title_extras(ctx, ui);
    wire_trailer(ctx, ui);
}

fn wire_episode_controls(ctx: &BridgeContext, ui: &CloudStream) {
    let c = ctx.clone();
    ui.on_season_chosen(move |label| choose_season(&c, &label));
    let c = ctx.clone();
    ui.on_toggle_episode_sort(move || {
        if let Some(ui) = c.window() {
            let mut session = c.session.borrow_mut();
            session.details.episodes_descending = !session.details.episodes_descending;
            session.details.episode_chunk = 0;
            drop(session);
            show_episode_list(&c, &ui);
        }
    });
    let c = ctx.clone();
    ui.on_select_episode_macro(move |macro_idx| {
        if let Some(ui) = c.window() {
            let chunk = row(macro_idx) * MACRO_CHUNK_COUNT;
            tracing::debug!(macro_idx, chunk, "selected episode macro range");
            c.session.borrow_mut().details.episode_chunk = chunk;
            show_episode_list(&c, &ui);
        }
    });
    let c = ctx.clone();
    ui.on_select_episode_range(move |sub_idx| {
        if let Some(ui) = c.window() {
            let macro_idx = row(ui.get_episode_active_macro());
            let chunk = macro_idx * MACRO_CHUNK_COUNT + row(sub_idx);
            tracing::debug!(macro_idx, sub_idx, chunk, "selected episode sub-range");
            c.session.borrow_mut().details.episode_chunk = chunk;
            show_episode_list(&c, &ui);
        }
    });
}

/// Shows the season whose tab says `label`.
fn choose_season(ctx: &BridgeContext, label: &str) {
    let Some(ui) = ctx.window() else {
        return;
    };
    let season = {
        let session = ctx.session.borrow();
        season_for_label(
            &session.episodes,
            &session.details.extras.season_names,
            label,
        )
    };
    let Some(season) = season else {
        tracing::warn!(%label, "a season tab that the page does not list was picked");
        return;
    };
    tracing::debug!(%label, season, "selected details season tab");
    ui.set_season_filter(season);
    ctx.session.borrow_mut().details.episode_chunk = 0;
    show_episode_list(ctx, &ui);
}

/// What the title page shows after close (loading must be off or the busy strip sticks).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct DetailsClosedFlags {
    pub(crate) loading: bool,
    pub(crate) open_busy: bool,
}

/// The UI flags after the viewer closes the title page.
pub(crate) fn details_closed_flags() -> DetailsClosedFlags {
    DetailsClosedFlags {
        loading: false,
        open_busy: false,
    }
}

/// Closes the title page and restores only the visible viewport of the underlying tab.
pub(crate) fn close_details(ctx: &BridgeContext) {
    if let Some(ui) = ctx.window() {
        prepare_home_before_reveal(ctx, &ui);
    }
    close_details_without_resume(ctx);
    if let Some(ui) = ctx.window() {
        on_details_closed(ctx, &ui);
    }
}

/// Ensures Home's Continue-watching model is populated before `teardown_details` clears
/// `details-title` (which mounts `HomePage`), preventing a post-mount vertical layout reflow.
fn prepare_home_before_reveal(ctx: &BridgeContext, ui: &CloudStream) {
    if MainTab::from_index(ui.get_tab()) == MainTab::Home
        && ui.get_home_layout() != HomeLayout::LiveGuide
    {
        refresh_continue_watching_data(ctx, ui);
    }
}

/// Closes the title page without re-hydrating the underlying tab (used right before switching tabs).
pub(crate) fn close_details_without_resume(ctx: &BridgeContext) {
    let Some(ui) = ctx.window() else {
        return;
    };
    teardown_details(ctx, &ui);
    let flags = details_closed_flags();
    ui.set_details_loading(flags.loading);
    ui.set_open_busy(flags.open_busy);
    restore_focus(ctx, &ui);
}

/// Adds the title page's title to the Library, or takes it out.
fn toggle_bookmark(ctx: &BridgeContext) {
    let Some(ui) = ctx.window() else {
        return;
    };
    let details = ctx.session.borrow().details.clone();
    let library = &ctx.services.library;
    let result = if ui.get_details_bookmarked() {
        library.remove_bookmark(&details.provider, &details.url)
    } else {
        library.add_bookmark(&Bookmark {
            provider: details.provider.clone(),
            url: details.url.clone(),
            name: ui.get_details_title().to_string(),
            poster_url: details.poster_url.clone(),
            media_type: Some(details.media_type.clone()).filter(|kind| !kind.is_empty()),
            added_at_ms: ctx.services.clock.now_ms(),
        })
    };
    match result {
        Ok(()) => ui.set_details_bookmarked(!ui.get_details_bookmarked()),
        Err(error) => {
            tracing::warn!(%error, "the bookmark could not be changed");
            ui.set_notice("Could not change the Library".into());
        }
    }
    if is_tab_foreground(&ui, crate::layer_stack::MainTab::Library) {
        show_library(ctx, &ui);
    }
}

/// Plays the first aired episode of the shown season, or the movie when the title lists no
/// episodes. When a series season has only upcoming episodes, explains why instead of opening a
/// stream.
fn play_details(ctx: &BridgeContext) {
    let season = ctx.window().map_or(1, |ui| ui.get_season_filter());
    let now_ms = ctx.services.clock.now_ms();
    let (has_episodes, first) = {
        let session = ctx.session.borrow();
        (
            !session.episodes.is_empty(),
            first_playable_episode_in_season(&session.episodes, season, now_ms),
        )
    };
    if let Some(index) = first {
        tracing::debug!(season, index, "play_details chose first aired episode");
        return play_episode(ctx, index);
    }
    if has_episodes {
        tracing::debug!(
            season,
            "blocked play_details: season has only upcoming episodes"
        );
        if let Some(ui) = ctx.window() {
            ui.set_notice("No aired episodes in this season yet.".into());
        }
        return;
    }
    play_movie_details(ctx);
}

fn play_movie_details(ctx: &BridgeContext) {
    let title = ctx
        .window()
        .map(|ui| ui.get_details_title().to_string())
        .unwrap_or_default();
    let details = ctx.session.borrow().details.clone();
    let item = PlaybackItem {
        provider: details.provider.clone(),
        media_key: details.media_key.clone(),
        title: title.clone(),
        detail_url: details.url.clone(),
        poster_url: details.poster_url.clone(),
        season: None,
        episode: None,
        next_episode: None,
        kind: if is_live_media(Some(details.media_type.as_str())) {
            PlaybackKind::LiveChannel
        } else {
            PlaybackKind::Title
        },
    };
    begin_open(ctx, item, details.data, &title);
}

/// Plays where the viewer left off: the remembered episode (switching back to its language group
/// if needed), or the movie when the title has no episodes. Never silently falls back to Episode 1
/// if a series' saved episode is missing from the provider's list.
fn resume_details(ctx: &BridgeContext) {
    let (wanted, has_episodes, provider) = {
        let session = ctx.session.borrow();
        (
            session.details.resume_target.clone(),
            !session.all_episodes.is_empty(),
            session.details.provider.clone(),
        )
    };
    let Some(target) = wanted else {
        return play_details(ctx);
    };
    if !has_episodes {
        return play_movie_details(ctx);
    }
    match find_resume_index(ctx, &target) {
        Some(index) => {
            tracing::debug!(
                %provider,
                index,
                season = ?target.season,
                episode = ?target.episode,
                "resuming saved episode"
            );
            play_episode(ctx, index);
        }
        None => {
            tracing::warn!(
                %provider,
                season = ?target.season,
                episode = ?target.episode,
                "saved resume episode is no longer listed by provider"
            );
            if let Some(ui) = ctx.window() {
                ui.set_notice("Saved episode is no longer listed by this provider.".into());
            }
        }
    }
}

fn find_resume_index(ctx: &BridgeContext, target: &ResumeTarget) -> Option<usize> {
    let exact = find_exact_episode_index(&ctx.session.borrow().episodes, &target.media_key);
    if exact.is_some() {
        return exact;
    }
    let exact_group = find_exact_group(&ctx.session.borrow().all_episodes, &target.media_key);
    if let Some(other_group) = exact_group {
        return switch_and_find_resume(ctx, other_group, target);
    }
    let structural = find_episode_index(&ctx.session.borrow().episodes, target);
    if structural.is_some() {
        return structural;
    }
    let other_group = find_resume_group(&ctx.session.borrow().all_episodes, target)?;
    switch_and_find_resume(ctx, other_group, target)
}

fn switch_and_find_resume(
    ctx: &BridgeContext,
    group: core_model::DubStatus,
    target: &ResumeTarget,
) -> Option<usize> {
    tracing::debug!(
        dub = ?group,
        season = ?target.season,
        episode = ?target.episode,
        "switched language group to resume episode"
    );
    if !switch_to_dub(ctx, group) {
        return None;
    }
    find_episode_index(&ctx.session.borrow().episodes, target)
}

/// Context needed to turn a title page episode into a [`PlaybackItem`].
pub(crate) struct EpisodePlaybackContext<'a> {
    pub(crate) details: &'a DetailsTarget,
    pub(crate) show_title: &'a str,
    pub(crate) now_ms: i64,
}

/// Plays episode `index` of the title page (provider order), refusing episodes that have not aired
/// yet with a clear notice.
pub(crate) fn play_episode(ctx: &BridgeContext, index: usize) {
    let show_title = ctx
        .window()
        .map(|ui| ui.get_details_title().to_string())
        .unwrap_or_default();
    let (details, episodes) = {
        let session = ctx.session.borrow();
        (session.details.clone(), session.episodes.clone())
    };
    let Some(episode) = episodes.get(index) else {
        return;
    };
    let now_ms = ctx.services.clock.now_ms();
    if is_episode_upcoming(episode.date_ms, &episode.name, now_ms) {
        report_upcoming_episode(ctx, &details.provider, episode, now_ms);
        return;
    }
    let context = EpisodePlaybackContext {
        details: &details,
        show_title: &show_title,
        now_ms,
    };
    let Some(item) = episode_item(&context, &episodes, index) else {
        return;
    };
    tracing::debug!(
        provider = %details.provider,
        index,
        season = ?item.season,
        episode = ?item.episode,
        dub = ?episode.dub,
        data_key = %core_model::stable_key(&episode.data),
        "opening selected episode"
    );
    let shown = format!("{show_title} — {} {}", episode.code, episode.name);
    let data = item.media_key.clone();
    begin_open(ctx, item, data, shown.trim());
}

fn report_upcoming_episode(ctx: &BridgeContext, provider: &str, episode: &EpisodeRow, now_ms: i64) {
    tracing::debug!(
        %provider,
        season = episode.season,
        episode = ?episode.episode,
        "blocked playback of upcoming episode"
    );
    if let Some(ui) = ctx.window() {
        let zone = *chrono::Local::now().offset();
        ui.set_notice(upcoming_notice(episode, now_ms, zone).into());
    }
}

/// The item for episode `index`: saved under the show's title with its season and episode, and the
/// following episode for auto-advance (omitted when the following episode is upcoming).
pub(crate) fn episode_item(
    context: &EpisodePlaybackContext<'_>,
    episodes: &[EpisodeRow],
    index: usize,
) -> Option<PlaybackItem> {
    let episode = episodes.get(index)?;
    if is_episode_upcoming(episode.date_ms, &episode.name, context.now_ms) {
        return None;
    }
    let next_episode = episodes
        .get(index + 1)
        .filter(|next| !is_episode_upcoming(next.date_ms, &next.name, context.now_ms))
        .map(|next| NextEpisode {
            media_key: next.data.clone(),
            season: (next.season >= 0).then_some(next.season),
            episode: next.episode,
        });
    Some(PlaybackItem {
        provider: context.details.provider.clone(),
        media_key: episode.data.clone(),
        title: context.show_title.to_owned(),
        detail_url: context.details.url.clone(),
        poster_url: context.details.poster_url.clone(),
        season: (episode.season >= 0).then_some(episode.season),
        episode: episode.episode,
        next_episode,
        kind: PlaybackKind::Title,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(data: &str, season: i32, episode: Option<i32>) -> EpisodeRow {
        EpisodeRow {
            name: format!("Episode {data}"),
            code: String::new(),
            data: data.to_owned(),
            watched: false,
            season,
            episode,
            ..EpisodeRow::default()
        }
    }

    #[test]
    fn episode_item_carries_numbers_poster_and_next_episode() {
        let details = DetailsTarget {
            provider: "P".into(),
            url: "https://p/show".into(),
            poster_url: Some("https://p/poster.jpg".into()),
            ..DetailsTarget::default()
        };
        let context = EpisodePlaybackContext {
            details: &details,
            show_title: "Show",
            now_ms: 1_000,
        };
        let episodes = [row("e1", 1, Some(1)), row("e2", 1, Some(2))];
        let first = episode_item(&context, &episodes, 0).expect("first");
        assert_eq!((first.season, first.episode), (Some(1), Some(1)));
        assert_eq!(first.title, "Show");
        assert_eq!(first.poster_url.as_deref(), Some("https://p/poster.jpg"));
        assert_eq!(
            first.next_episode.map(|next| next.media_key),
            Some("e2".to_owned())
        );
        let last = episode_item(&context, &episodes, 1).expect("last");
        assert!(last.next_episode.is_none());
        assert!(episode_item(&context, &episodes, 2).is_none());
    }

    #[test]
    fn episode_item_omits_upcoming_next_episode_and_blocks_upcoming_target() {
        let details = DetailsTarget::default();
        let context = EpisodePlaybackContext {
            details: &details,
            show_title: "Show",
            now_ms: 10_000,
        };
        let mut dated_upcoming = row("e2", 1, Some(2));
        dated_upcoming.date_ms = Some(20_000);
        let mut tagged_upcoming = row("e3", 1, Some(3));
        tagged_upcoming.name = "TBA [UPCOMING]".to_owned();

        let by_date = [row("e1", 1, Some(1)), dated_upcoming];
        let aired = episode_item(&context, &by_date, 0).expect("aired episode");
        assert!(aired.next_episode.is_none(), "future air date blocks next");
        assert!(episode_item(&context, &by_date, 1).is_none());

        let by_tag = [row("e1", 1, Some(1)), tagged_upcoming];
        let aired = episode_item(&context, &by_tag, 0).expect("aired episode");
        assert!(aired.next_episode.is_none(), "[UPCOMING] tag blocks next");
        assert!(episode_item(&context, &by_tag, 1).is_none());
    }

    #[test]
    fn episode_item_unknown_season_is_none() {
        let details = DetailsTarget::default();
        let context = EpisodePlaybackContext {
            details: &details,
            show_title: "Show",
            now_ms: 1_000,
        };
        let item = episode_item(&context, &[row("e", -1, None)], 0).expect("item");
        assert_eq!((item.season, item.episode), (None, None));
    }

    #[test]
    fn details_closed_flags_clear_loading_and_open_busy() {
        assert_eq!(
            details_closed_flags(),
            DetailsClosedFlags {
                loading: false,
                open_busy: false,
            }
        );
    }
}
