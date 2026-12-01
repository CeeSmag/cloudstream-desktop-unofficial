//! The player's Sources menu on screen: its rows, its filters and their toggles.

use slint::{Model, ModelRc, SharedString, VecModel};

use crate::source_menu::{abbreviation, source_menu, SourceList, SourceMenu, Tier};
use crate::{CloudStream, FilterChip, SourceItem, SourceMenuInfo};

use super::bridge_context::BridgeContext;
use super::seek_source_preference::allows_from_start;

/// The resolution toggles, in the order the panel shows them.
const TIERS: [(Tier, &str); 2] = [(Tier::Hd, "1080p"), (Tier::Uhd, "2160p")];

pub(crate) fn wire_source_picker(ctx: &BridgeContext, ui: &CloudStream) {
    let c = ctx.clone();
    ui.on_toggle_source_tier(move |at| {
        let tier = usize::try_from(at)
            .ok()
            .and_then(|at| TIERS.get(at))
            .map(|(tier, _)| *tier);
        if let Some(tier) = tier {
            c.session.borrow_mut().source_filter.toggle_tier(tier);
            show_sources(&c);
        }
    });
    let c = ctx.clone();
    ui.on_toggle_source_subtitle(move |at| {
        let language = usize::try_from(at)
            .ok()
            .and_then(|at| preferred_subtitles(&c).get(at).copied());
        if let Some(language) = language {
            c.session
                .borrow_mut()
                .source_filter
                .toggle_subtitle(language.name);
            show_sources(&c);
        }
    });
}

/// Rebuilds the menu from the open video's sources and the viewer's filters.
pub(crate) fn show_sources(ctx: &BridgeContext) {
    let Some(ui) = ctx.window() else {
        return;
    };
    let preferred = preferred_subtitles(ctx);
    let allow_from_start = allows_from_start(ctx);
    let session = ctx.session.borrow();
    let open = session.live.snapshot();
    let list = SourceList {
        links: &open.links,
        subtitles: &open.subtitles,
        selected: session.selected,
        preferred: &preferred,
        allow_from_start,
    };
    let menu = source_menu(&list, &session.source_filter);
    let filter = session.source_filter.clone();
    drop(session);
    show_rows(&ui, menu.rows.iter().map(source_item).collect());
    let subtitles = preferred
        .iter()
        .map(|language| FilterChip {
            label: abbreviation(language.name).into(),
            count: SharedString::new(),
            on: filter.subtitles.iter().any(|name| name == language.name),
        })
        .collect();
    ui.set_source_info(menu_info(&menu, filter.tier, subtitles));
}

/// Puts `rows` into the menu's list in place. Check results arrive every few hundred milliseconds
/// while the menu is open: a new list would rebuild every row and drop a click the viewer is in
/// the middle of (pressed on the old row, released on the new one).
fn show_rows(ui: &CloudStream, rows: Vec<SourceItem>) {
    let model = ui.get_sources();
    let Some(shown) = model.as_any().downcast_ref::<VecModel<SourceItem>>() else {
        ui.set_sources(ModelRc::new(VecModel::from(rows)));
        return;
    };
    let kept = rows.len();
    for (at, row) in rows.into_iter().enumerate() {
        if at < shown.row_count() {
            shown.set_row_data(at, row);
        } else {
            shown.push(row);
        }
    }
    while shown.row_count() > kept {
        shown.remove(kept);
    }
}

fn menu_info(
    menu: &SourceMenu,
    toggled: Option<Tier>,
    subtitles: Vec<FilterChip>,
) -> SourceMenuInfo {
    let tiers = TIERS
        .iter()
        .map(|(tier, label)| FilterChip {
            label: (*label).into(),
            count: match tier {
                Tier::Hd => menu.hd_count,
                Tier::Uhd => menu.uhd_count,
            }
            .to_string()
            .into(),
            on: toggled == Some(*tier),
        })
        .collect::<Vec<_>>();
    SourceMenuInfo {
        total: count(menu.total),
        resolution_shown: count(menu.resolution_shown),
        subtitle_shown: count(menu.subtitle_shown),
        tiers: ModelRc::new(VecModel::from(tiers)),
        subtitles: ModelRc::new(VecModel::from(subtitles)),
    }
}

fn source_item(row: &crate::source_menu::SourceRow) -> SourceItem {
    SourceItem {
        index: count(row.index),
        label: row.label.clone().into(),
        kind: row.kind.clone().into(),
        size: row.size.clone().into(),
        flags: ModelRc::new(VecModel::from(
            row.flags.iter().map(SharedString::from).collect::<Vec<_>>(),
        )),
        checking: row.checking,
        working: row.working,
        selected: row.selected,
        from_start_only: row.from_start_only,
    }
}

fn count(value: usize) -> i32 {
    i32::try_from(value).unwrap_or(i32::MAX)
}

/// The viewer's preferred subtitle languages (the subtitle filter's toggles), in their order.
fn preferred_subtitles(ctx: &BridgeContext) -> Vec<player_api::Language> {
    ctx.services
        .settings
        .preferred_subtitles()
        .unwrap_or_else(|error| {
            tracing::warn!(%error, "cannot read the preferred subtitle languages");
            Vec::new()
        })
}

#[cfg(test)]
#[path = "source_picker_window_tests.rs"]
mod window_tests;
