//! The title page: play, resume, episodes, seasons, close.

use app_services::{is_live_media, NextEpisode, PlaybackItem, PlaybackKind};
use core_model::Bookmark;

use crate::dub_groups::resume_group;
use crate::episode_groups::{first_episode_in_season, season_for_label, MACRO_CHUNK_COUNT};
use crate::posters::{empty_cast, empty_episodes};
use crate::request_tickets::RequestKind;
use crate::ui_events::EpisodeRow;
use crate::CloudStream;

use super::bridge_context::BridgeContext;
use super::catalog_events::show_library;
use super::details_artwork::forget_details_artwork;
use super::details_view::show_episode_list;
use super::dub_picker::{show_dub_picker, switch_to_dub, wire_dub_picker};
use super::focus_navigation::restore_focus;
use super::home_callbacks::row;
use super::session::DetailsTarget;
use super::stream_opening::begin_open;
use super::title_extras_view::{clear_title_extras, wire_title_extras};
use super::trailer_playback::wire_trailer;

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
    ui.on_skip_checks(move || c.session.borrow().control.skip_checks());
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
            c.session.borrow_mut().details.episode_chunk = row(macro_idx) * MACRO_CHUNK_COUNT;
            show_episode_list(&c, &ui);
        }
    });
    let c = ctx.clone();
    ui.on_select_episode_range(move |sub_idx| {
        if let Some(ui) = c.window() {
            let macro_idx = row(ui.get_episode_active_macro());
            c.session.borrow_mut().details.episode_chunk =
                macro_idx * MACRO_CHUNK_COUNT + row(sub_idx);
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

/// Closes the title page; its late answer and a video still opening from it are dropped.
pub(crate) fn close_details(ctx: &BridgeContext) {
    let Some(ui) = ctx.window() else {
        return;
    };
    {
        let mut session = ctx.session.borrow_mut();
        session.tickets.cancel(RequestKind::Details);
        if ui.get_open_busy() {
            session.abandon_open();
        }
    }
    forget_details_artwork(ctx);
    let flags = details_closed_flags();
    ui.set_details_loading(flags.loading);
    ui.set_open_busy(flags.open_busy);
    ui.set_open_status("".into());
    ui.set_sources_loading(false);
    ui.set_sources_status("".into());
    ui.set_subtitles_loading(false);
    ui.set_subtitles_status("".into());
    ui.set_details_title("".into());
    ui.set_details_poster(slint::Image::default());
    ui.set_details_backdrop(slint::Image::default());
    ui.set_details_cast_items(empty_cast());
    ui.set_episode_total_count(0);
    ui.set_episodes(empty_episodes());
    show_dub_picker(&ui, &[], None);
    clear_title_extras(ctx, &ui);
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
    show_library(ctx, &ui);
}

/// Plays the first episode of the shown season, or the movie when the title lists no episodes.
fn play_details(ctx: &BridgeContext) {
    let season = ctx.window().map_or(1, |ui| ui.get_season_filter());
    let first = first_episode_in_season(&ctx.session.borrow().episodes, season);
    if let Some(index) = first {
        return play_episode(ctx, index);
    }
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
/// if needed), else the title itself.
fn resume_details(ctx: &BridgeContext) {
    let wanted = ctx.session.borrow().details.resume_media_key.clone();
    let Some(key) = wanted else {
        return play_details(ctx);
    };
    match find_resume_index(ctx, &key) {
        Some(index) => play_episode(ctx, index),
        None => play_details(ctx),
    }
}

fn find_resume_index(ctx: &BridgeContext, key: &str) -> Option<usize> {
    if let Some(index) = ctx
        .session
        .borrow()
        .episodes
        .iter()
        .position(|row| row.data == key)
    {
        return Some(index);
    }
    let other_group = resume_group(&ctx.session.borrow().all_episodes, key)?;
    tracing::debug!(dub = ?other_group, "switched language group to resume episode");
    if !switch_to_dub(ctx, other_group) {
        return None;
    }
    ctx.session
        .borrow()
        .episodes
        .iter()
        .position(|row| row.data == key)
}

/// Plays episode `index` of the title page (provider order).
pub(crate) fn play_episode(ctx: &BridgeContext, index: usize) {
    let show_title = ctx
        .window()
        .map(|ui| ui.get_details_title().to_string())
        .unwrap_or_default();
    let (details, episodes) = {
        let session = ctx.session.borrow();
        (session.details.clone(), session.episodes.clone())
    };
    let Some(item) = episode_item(&details, &episodes, index, &show_title) else {
        return;
    };
    let shown = episodes
        .get(index)
        .map(|episode| format!("{show_title} — {} {}", episode.code, episode.name))
        .unwrap_or_else(|| show_title.clone());
    let data = item.media_key.clone();
    begin_open(ctx, item, data, shown.trim());
}

/// The item for episode `index`: saved under the show's title with its season and episode, and the
/// following episode for auto-advance.
pub(crate) fn episode_item(
    details: &DetailsTarget,
    episodes: &[EpisodeRow],
    index: usize,
    show_title: &str,
) -> Option<PlaybackItem> {
    let episode = episodes.get(index)?;
    let next_episode = episodes.get(index + 1).map(|next| NextEpisode {
        media_key: next.data.clone(),
        season: (next.season >= 0).then_some(next.season),
        episode: next.episode,
    });
    Some(PlaybackItem {
        provider: details.provider.clone(),
        media_key: episode.data.clone(),
        title: show_title.to_owned(),
        detail_url: details.url.clone(),
        poster_url: details.poster_url.clone(),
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
        let episodes = [row("e1", 1, Some(1)), row("e2", 1, Some(2))];
        let first = episode_item(&details, &episodes, 0, "Show").expect("first");
        assert_eq!((first.season, first.episode), (Some(1), Some(1)));
        assert_eq!(first.title, "Show");
        assert_eq!(first.poster_url.as_deref(), Some("https://p/poster.jpg"));
        assert_eq!(
            first.next_episode.map(|next| next.media_key),
            Some("e2".to_owned())
        );
        let last = episode_item(&details, &episodes, 1, "Show").expect("last");
        assert!(last.next_episode.is_none());
        assert!(episode_item(&details, &episodes, 2, "Show").is_none());
    }

    #[test]
    fn episode_item_unknown_season_is_none() {
        let details = DetailsTarget::default();
        let item = episode_item(&details, &[row("e", -1, None)], 0, "Show").expect("item");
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
