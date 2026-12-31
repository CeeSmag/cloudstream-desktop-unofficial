//! The title page's episode list (selected season, sort order, 20-episode ranges, and thumbnails).

use chrono::FixedOffset;
use slint::{Model, ModelRc, VecModel};

use crate::episode_facts::{
    episode_facts_line, has_upcoming_tag, strip_upcoming_tag, EpisodeFacts,
};
use crate::episode_groups::{
    chunk_count, chunk_slice, first_playable_episode_in_season, macro_labels,
    range_labels_for_macro, season_episodes, season_label, MACRO_CHUNK_COUNT,
};
use crate::posters::string_model;
use crate::ui_events::EpisodeRow;
use crate::{CloudStream, EpisodeItem};

use super::bridge_context::BridgeContext;
use super::details_artwork::cancel_episode_stills;
use super::details_viewport_hydration::sync_details_episodes;

/// Rebuilds the visible episode cards, range pills, and Play/Resume button visibility.
pub(crate) fn show_episode_list(ctx: &BridgeContext, ui: &CloudStream) {
    cancel_episode_stills(ctx);
    let season = ui.get_season_filter();
    let (ascending, chunk, resume_key, episodes) = {
        let session = ctx.session.borrow();
        (
            !session.details.episodes_descending,
            session.details.episode_chunk,
            session.details.resume_media_key.clone(),
            session.episodes.clone(),
        )
    };
    let sorted = season_episodes(&episodes, season, ascending);
    let total_chunks = chunk_count(sorted.len());
    let clamped_chunk = chunk.min(total_chunks.saturating_sub(1));
    ctx.session.borrow_mut().details.episode_chunk = clamped_chunk;
    let active_macro = clamped_chunk / MACRO_CHUNK_COUNT;
    let active_range = clamped_chunk % MACRO_CHUNK_COUNT;

    let now = Now::read(ctx);
    let rows: Vec<EpisodeItem> = chunk_slice(&sorted, clamped_chunk)
        .iter()
        .map(|(index, row)| to_episode_item(*index, row, now))
        .collect();

    ui.set_episodes(ModelRc::new(VecModel::from(rows)));
    ui.set_episode_total_count(i32::try_from(sorted.len()).unwrap_or(i32::MAX));
    ui.set_episodes_ascending(ascending);
    let names = ctx.session.borrow().details.extras.season_names.clone();
    ui.set_active_season_label(season_label(season, &names).into());
    apply_episode_range_pills(ui, &sorted, active_macro, active_range);
    update_play_buttons(
        ui,
        PlayButtonState {
            episodes: &episodes,
            season,
            resume_key: resume_key.as_deref(),
            now_ms: now.ms,
        },
    );
    sync_details_episodes(ctx, ui);
}

/// Puts the episodes' new progress bars and watched marks on the cards on screen and follows with
/// the Play buttons. The cards are changed in place, so they keep their pictures and the page its
/// scroll place.
pub(crate) fn show_watched_marks(ctx: &BridgeContext, ui: &CloudStream) {
    let (resume_key, episodes) = {
        let session = ctx.session.borrow();
        (
            session.details.resume_media_key.clone(),
            session.episodes.clone(),
        )
    };
    let cards = ui.get_episodes();
    for at in 0..cards.row_count() {
        let Some(mut card) = cards.row_data(at) else {
            continue;
        };
        let row = usize::try_from(card.index)
            .ok()
            .and_then(|index| episodes.get(index));
        let Some(row) =
            row.filter(|row| (row.progress, row.watched) != (card.progress, card.watched))
        else {
            continue;
        };
        (card.progress, card.watched) = (row.progress, row.watched);
        cards.set_row_data(at, card);
    }
    update_play_buttons(
        ui,
        PlayButtonState {
            episodes: &episodes,
            season: ui.get_season_filter(),
            resume_key: resume_key.as_deref(),
            now_ms: ctx.services.clock.now_ms(),
        },
    );
}

fn apply_episode_range_pills(
    ui: &CloudStream,
    sorted: &[(usize, &EpisodeRow)],
    active_macro: usize,
    active_range: usize,
) {
    ui.set_episode_macro_labels(string_model(macro_labels(sorted)));
    ui.set_episode_active_macro(i32::try_from(active_macro).unwrap_or(0));
    ui.set_episode_range_labels(string_model(range_labels_for_macro(sorted, active_macro)));
    ui.set_episode_active_range(i32::try_from(active_range).unwrap_or(0));
}

fn to_episode_item(index: usize, row: &EpisodeRow, now: Now) -> EpisodeItem {
    let facts = EpisodeFacts {
        date_ms: row.date_ms,
        run_time_minutes: row.run_time_minutes,
        score: row.score,
        upcoming_tagged: has_upcoming_tag(&row.name),
    };
    let (facts, upcoming) = episode_facts_line(facts, now.ms, now.zone);
    let display_name = if upcoming {
        strip_upcoming_tag(&row.name)
    } else {
        row.name.clone()
    };
    EpisodeItem {
        name: display_name.into(),
        episode_label: row.episode_label.clone().into(),
        data: row.data.clone().into(),
        watched: row.watched,
        progress: row.progress,
        description: row.description.clone().into(),
        index: i32::try_from(index).unwrap_or(i32::MAX),
        poster: row.poster_url.clone().unwrap_or_default().into(),
        image: slint::Image::default(),
        facts: facts.into(),
        upcoming,
    }
}

/// The time the cards are built at, in the viewer's time zone.
#[derive(Debug, Clone, Copy)]
struct Now {
    ms: i64,
    zone: FixedOffset,
}

impl Now {
    fn read(ctx: &BridgeContext) -> Self {
        Self {
            ms: ctx.services.clock.now_ms(),
            zone: *chrono::Local::now().offset(),
        }
    }
}

struct PlayButtonState<'a> {
    episodes: &'a [EpisodeRow],
    season: i32,
    resume_key: Option<&'a str>,
    now_ms: i64,
}

fn update_play_buttons(ui: &CloudStream, state: PlayButtonState<'_>) {
    let first = first_playable_episode_in_season(state.episodes, state.season, state.now_ms);
    ui.set_play_label(play_label(state.episodes, state.season, state.now_ms).into());
    let first_key = first
        .and_then(|idx| state.episodes.get(idx))
        .map(|ep| ep.data.as_str());
    let show_secondary = match (state.resume_key, first_key) {
        (Some(resume), Some(first_ep)) if !resume.is_empty() => resume != first_ep,
        _ => false,
    };
    ui.set_show_secondary_play(show_secondary);
}

/// `"Play S1 E1"` for a show, `"Upcoming"` when every episode in the season is upcoming, or
/// `"Play"` for a movie.
pub(crate) fn play_label(episodes: &[EpisodeRow], season: i32, now_ms: i64) -> String {
    let first = first_playable_episode_in_season(episodes, season, now_ms)
        .and_then(|index| episodes.get(index));
    match first {
        Some(row) => match row.episode {
            Some(number) if season > 0 => format!("Play S{season} E{number}"),
            Some(number) => format!("Play E{number}"),
            None => "Play".to_owned(),
        },
        None if season_episodes(episodes, season, true).is_empty() => "Play".to_owned(),
        None => "Upcoming".to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn numbered(season: i32, episode: i32) -> EpisodeRow {
        EpisodeRow {
            season,
            episode: Some(episode),
            ..EpisodeRow::default()
        }
    }

    #[test]
    fn play_label_follows_selected_season() {
        let episodes = [numbered(2, 1), numbered(1, 2), numbered(1, 1)];
        assert_eq!(play_label(&episodes, 1, 0), "Play S1 E1");
        assert_eq!(play_label(&episodes, 2, 0), "Play S2 E1");
        assert_eq!(play_label(&[], 1, 0), "Play", "a movie");
        assert_eq!(play_label(&[numbered(0, 4)], 0, 0), "Play E4");
    }

    #[test]
    fn play_label_skips_upcoming_episodes_and_marks_all_upcoming_season() {
        let mut upcoming = numbered(2, 1);
        upcoming.date_ms = Some(5_000);
        let aired = numbered(2, 2);
        assert_eq!(
            play_label(&[upcoming.clone(), aired], 2, 1_000),
            "Play S2 E2"
        );
        assert_eq!(play_label(&[upcoming], 2, 1_000), "Upcoming");
    }
}
