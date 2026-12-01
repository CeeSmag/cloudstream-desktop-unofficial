//! The Dub / Sub pills of a title page: which language group's episodes the page lists.

use core_model::DubStatus;
use slint::ComponentHandle;

use app_services::UiServices;

use crate::dub_groups::{
    dub_from_label, dub_label, dub_options, rows_of_group, PREFERRED_DUB_CHOICES,
};
use crate::episode_groups::{
    chunk_start, nearest_chunk, season_episodes, season_labels, season_numbers,
};
use crate::posters::string_model;
use crate::{CloudStream, DubChoice, PreferredDub};

use super::bridge_context::BridgeContext;
use super::catalog_events::refresh_search_results;
use super::details_view::show_episode_list;
use super::home_callbacks::row;

pub(crate) fn wire_dub_picker(ctx: &BridgeContext, ui: &CloudStream) {
    let c = ctx.clone();
    ui.global::<DubChoice>()
        .on_chosen(move |index| choose_dub(&c, row(index)));
    let preferred = ui.global::<PreferredDub>();
    let c = ctx.clone();
    preferred.on_chosen(move |label| set_preferred_dub(&c, &label));
    let c = ctx.clone();
    preferred.on_set_show_dub_badges(move |enabled| set_badge_flag(&c, true, enabled));
    let c = ctx.clone();
    preferred.on_set_show_sub_badges(move |enabled| set_badge_flag(&c, false, enabled));
    let c = ctx.clone();
    preferred.on_toggle_search_dub(move |label| toggle_search_dub(&c, &label));
}

/// Shows the default group, poster badge toggles, and search Sub/Dub filter in Settings.
pub(crate) fn show_preferred_dub(ui: &CloudStream, services: &UiServices) {
    let preferred = ui.global::<PreferredDub>();
    preferred.set_labels(string_model(
        PREFERRED_DUB_CHOICES.map(|dub| dub_label(dub).to_owned()),
    ));
    match services.settings.preferred_dub() {
        Ok(dub) => preferred.set_value(dub_label(dub).into()),
        Err(error) => tracing::warn!(%error, "could not read the preferred language group"),
    }
    preferred.set_show_dub_badges(services.settings.show_dub_badges().unwrap_or(true));
    preferred.set_show_sub_badges(services.settings.show_sub_badges().unwrap_or(true));
    let filter = services
        .settings
        .search_dub_filter()
        .unwrap_or_else(|error| {
            tracing::warn!(%error, "could not read search dub filter; assuming all");
            vec![DubStatus::None, DubStatus::Subbed, DubStatus::Dubbed]
        });
    apply_search_dub_flags(&preferred, &filter);
}

fn apply_search_dub_flags(preferred: &PreferredDub<'_>, active: &[DubStatus]) {
    preferred.set_search_show_sub(active.contains(&DubStatus::Subbed));
    preferred.set_search_show_dub(active.contains(&DubStatus::Dubbed));
    preferred.set_search_show_other(active.contains(&DubStatus::None));
}

fn status_from_filter_label(label: &str) -> Option<DubStatus> {
    match label {
        "Sub" => Some(DubStatus::Subbed),
        "Dub" => Some(DubStatus::Dubbed),
        "Other" => Some(DubStatus::None),
        _ => None,
    }
}

fn toggle_search_dub(ctx: &BridgeContext, label: &str) {
    let Some(toggled) = status_from_filter_label(label) else {
        tracing::warn!(%label, "unknown search dub filter label ignored");
        return;
    };
    let mut active = ctx
        .services
        .settings
        .search_dub_filter()
        .unwrap_or_else(|_| vec![DubStatus::None, DubStatus::Subbed, DubStatus::Dubbed]);
    if let Some(pos) = active.iter().position(|status| *status == toggled) {
        active.remove(pos);
    } else {
        active.push(toggled);
    }
    tracing::debug!(?toggled, ?active, "search dub filter changed");
    match ctx.services.settings.set_search_dub_filter(&active) {
        Ok(()) => {
            if let Some(ui) = ctx.window() {
                apply_search_dub_flags(&ui.global::<PreferredDub>(), &active);
                refresh_search_results(ctx, &ui);
            }
        }
        Err(error) => tracing::warn!(%error, "could not save search dub filter"),
    }
}

fn set_badge_flag(ctx: &BridgeContext, is_dub: bool, enabled: bool) {
    let kind = if is_dub { "dub" } else { "sub" };
    tracing::debug!(kind, enabled, "poster badge visibility changed");
    let saved = if is_dub {
        ctx.services.settings.set_show_dub_badges(enabled)
    } else {
        ctx.services.settings.set_show_sub_badges(enabled)
    };
    match saved {
        Ok(()) => {
            if let Some(ui) = ctx.window() {
                let preferred = ui.global::<PreferredDub>();
                if is_dub {
                    preferred.set_show_dub_badges(enabled);
                } else {
                    preferred.set_show_sub_badges(enabled);
                }
            }
        }
        Err(error) => tracing::warn!(kind, %error, "could not save poster badge setting"),
    }
}

fn set_preferred_dub(ctx: &BridgeContext, label: &str) {
    let Some(dub) = dub_from_label(label) else {
        tracing::warn!(%label, "unknown language group choice ignored");
        return;
    };
    tracing::debug!(?dub, "preferred language group changed");
    match ctx.services.settings.set_preferred_dub(dub) {
        Ok(()) => {
            if let Some(ui) = ctx.window() {
                ui.global::<PreferredDub>().set_value(label.into());
            }
        }
        Err(error) => tracing::warn!(%error, "could not save the preferred language group"),
    }
}

/// Shows the pills of `options` with `shown` selected; one group or none shows no pills.
pub(crate) fn show_dub_picker(ui: &CloudStream, options: &[DubStatus], shown: Option<DubStatus>) {
    let picker = ui.global::<DubChoice>();
    picker.set_labels(string_model(
        options.iter().map(|dub| dub_label(*dub).to_owned()),
    ));
    let active = shown
        .and_then(|dub| options.iter().position(|option| *option == dub))
        .unwrap_or(0);
    picker.set_active(i32::try_from(active).unwrap_or(0));
}

/// Switches the open title page to `dub` when that group exists; returns whether it switched.
pub(crate) fn switch_to_dub(ctx: &BridgeContext, dub: DubStatus) -> bool {
    let index = {
        let session = ctx.session.borrow();
        dub_options(&session.all_episodes)
            .iter()
            .position(|option| *option == dub)
    };
    let Some(index) = index else {
        return false;
    };
    choose_dub(ctx, index);
    true
}

/// The viewer picked the group at `index`: list its episodes, keep the season (or nearest) and
/// the range nearest the one shown, and remember the choice for this title (as the official app's
/// `changeDubStatus`).
fn choose_dub(ctx: &BridgeContext, index: usize) {
    let Some(ui) = ctx.window() else {
        return;
    };
    let Some(change) = switch_group(ctx, index, ui.get_season_filter()) else {
        return;
    };
    tracing::debug!(provider = %change.provider, dub = ?change.dub, "language group chosen");
    remember_shown_group(ctx, &change.provider, &change.url, change.dub);
    let season = keep_season(&ctx.session.borrow().episodes, ui.get_season_filter());
    ui.set_season_filter(season);
    keep_range(ctx, season, change.range_start);
    let labels = {
        let session = ctx.session.borrow();
        season_labels(&session.episodes, &session.details.extras.season_names)
    };
    ui.set_season_labels(string_model(labels));
    ui.global::<DubChoice>()
        .set_active(i32::try_from(index).unwrap_or(0));
    show_episode_list(ctx, &ui);
}

/// Stores `dub` as the group of the title. The official app does it whenever a group is shown
/// (`postEpisodeRange`: `setDub`), so a title keeps its group when the default changes later.
pub(crate) fn remember_shown_group(ctx: &BridgeContext, provider: &str, url: &str, dub: DubStatus) {
    if let Err(error) = ctx.services.library.set_dub_choice(provider, url, dub) {
        tracing::warn!(%error, "could not remember the language group of the title");
    }
}

/// Shows the range of `season` in the new group that starts nearest the one shown before.
fn keep_range(ctx: &BridgeContext, season: i32, range_start: i64) {
    let mut session = ctx.session.borrow_mut();
    let ascending = !session.details.episodes_descending;
    let chunk = nearest_chunk(
        &season_episodes(&session.episodes, season, ascending),
        range_start,
    );
    session.details.episode_chunk = chunk;
}

/// What changed when the shown group switched.
struct GroupChange {
    provider: String,
    url: String,
    dub: DubStatus,
    /// The episode the range shown before started at.
    range_start: i64,
}

/// Puts the group at `index` on the page's session; `None` when it is already shown or unknown.
fn switch_group(ctx: &BridgeContext, index: usize, shown_season: i32) -> Option<GroupChange> {
    let mut session = ctx.session.borrow_mut();
    let dub = dub_options(&session.all_episodes).get(index).copied()?;
    if session.details.dub == Some(dub) {
        return None;
    }
    let ascending = !session.details.episodes_descending;
    let range_start = chunk_start(
        &season_episodes(&session.episodes, shown_season, ascending),
        session.details.episode_chunk,
    );
    session.episodes = rows_of_group(&session.all_episodes, dub);
    session.details.dub = Some(dub);
    Some(GroupChange {
        provider: session.details.provider.clone(),
        url: session.details.url.clone(),
        dub,
        range_start,
    })
}

/// The season to show in the new group: `current` when the group has it, else the nearest season
/// (regular seasons come before specials in [`season_numbers`], so regular wins a tie).
fn keep_season(episodes: &[crate::ui_events::EpisodeRow], current: i32) -> i32 {
    season_numbers(episodes)
        .into_iter()
        .min_by_key(|season| (i64::from(*season) - i64::from(current)).abs())
        .unwrap_or(1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui_events::EpisodeRow;

    fn row(data: &str, season: i32) -> EpisodeRow {
        EpisodeRow {
            data: data.to_owned(),
            season,
            ..EpisodeRow::default()
        }
    }

    #[test]
    fn keep_season_keeps_the_shown_season_when_the_group_has_it() {
        let episodes = [row("a", 1), row("b", 2)];
        assert_eq!(keep_season(&episodes, 2), 2);
    }

    #[test]
    fn keep_season_falls_back_to_the_nearest_season() {
        let episodes = [row("a", 1), row("b", 4), row("c", 7)];
        assert_eq!(keep_season(&episodes, 5), 4);
        assert_eq!(keep_season(&episodes, 6), 7);
        assert_eq!(keep_season(&[row("a", 1)], 3), 1);
    }

    #[test]
    fn keep_season_prefers_regular_season_over_special_on_a_tie() {
        let episodes = [row("sp", 0), row("s2", 2)];
        assert_eq!(keep_season(&episodes, 1), 2);
    }
}
