//! The Home shown before the provider's full answer is there, and that answer put over it in place.
//!
//! At launch that is the last session's Home; without one, the rows that have arrived so far. The
//! full answer arrives seconds later while the viewer
//! may be scrolling it. So only what changed is touched: a shelf with the same titles keeps its
//! tiles, a tile with the same poster keeps its picture, and scroll, focus and an expanded shelf
//! follow their shelf. A row that could not be read keeps its saved titles.

use std::collections::HashMap;

use core_model::SearchResult;
use page_cache::PageId;
use slint::{ComponentHandle, Image, Model, SharedString, VecModel};

use crate::home_scroll::shift_home_scroll;
use crate::home_timing::HomeSource;
use crate::layer_stack::MainTab;
use crate::posters::{poster_rows_from_search, shelf_section, shelves_from_sections};
use crate::shelf_pager::collapsed_items;
use crate::ui_events::PosterKind;
use crate::{
    CloudStream, HomeExpanded, HomeLayout, HomePreview, HomeScroll, PosterItem, ShelfSection,
};

use super::bridge_context::BridgeContext;
use super::catalog_events::{replace_home, report_home_shown};
use super::focus_screens::{current_screen, screen_rows, FocusScreen};
use super::home_expanded::close_expanded_shelf;
use super::home_loading::{HomeContent, HomeShelf};
use super::home_preview::refresh_home_preview;
use super::layer_lifecycle::{is_tab_foreground, mark_tab_resident_full};
use super::layer_restore::apply_home_snapshot;
use super::layer_snapshots::HomePageSnapshot;
use super::live_guide::show_guide;
use super::poster_hydrate::hydrate_poster_images;
use super::viewport_hydration::top_home_shelf;
use super::viewport_pitches::Pitches;

/// Shown when nothing fresh could be read and the saved Home stays.
const STALE_HOME_NOTICE: &str = "Could not refresh Home. These are the titles from last time.";

/// A Home on screen that the provider's full answer still has to complete.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum UnfinishedHome {
    /// The one saved in the last session, of this provider.
    LastRun(String),
    /// The rows this provider has answered so far.
    FirstRows(String),
}

impl UnfinishedHome {
    fn provider(&self) -> &str {
        match self {
            Self::LastRun(provider) | Self::FirstRows(provider) => provider,
        }
    }
}

/// A Home row that could not be read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct FailedRow {
    /// The row's name in the provider's list.
    pub(crate) entry: String,
    /// How many of the shelves that were read come before it.
    pub(crate) before: usize,
}

/// Shows the Home saved in the last session when it belongs to the chosen provider.
pub(crate) fn show_saved_home(
    ctx: &BridgeContext,
    ui: &CloudStream,
    mut snap: HomePageSnapshot,
) -> bool {
    if snap.shelves.is_empty() || snap.provider != ui.get_selected_provider().as_str() {
        return false;
    }
    // A new launch starts the guide over, as it always did.
    snap.live_guide_provider = String::new();
    snap.live_guide_search = String::new();
    let provider = snap.provider.clone();
    apply_home_snapshot(ctx, ui, snap);
    ctx.session.borrow_mut().unfinished_home = Some(UnfinishedHome::LastRun(provider));
    mark_tab_resident_full(ctx, MainTab::Home);
    ui.set_starting(false);
    report_home_shown(ctx, HomeSource::Saved);
    true
}

/// Shows the next rows of a Home that is still loading: the first ones replace what Home shows,
/// the others go below them. The full answer follows, so rows are let go while the viewer is
/// elsewhere.
pub(crate) fn show_arrived_rows(ctx: &BridgeContext, ui: &CloudStream, rows: HomeContent) {
    if !is_tab_foreground(ui, MainTab::Home) {
        return;
    }
    let filling = UnfinishedHome::FirstRows(rows.provider.clone());
    let is_filling = {
        let session = ctx.session.borrow();
        session.unfinished_home.as_ref() == Some(&filling) && !session.home_shelves.is_empty()
    };
    let model = ui.get_home_shelves();
    match model.as_any().downcast_ref::<VecModel<ShelfSection>>() {
        Some(shown) if is_filling => {
            for shelf in &rows.shelves {
                shown.push(shelf_section(shelf));
            }
            ctx.session.borrow_mut().home_shelves.extend(rows.shelves);
            hydrate_poster_images(ctx, PosterKind::Shelf);
        }
        _ => {
            replace_home(ctx, ui, &rows);
            ctx.session.borrow_mut().unfinished_home = Some(filling);
            ui.set_starting(false);
            report_home_shown(ctx, HomeSource::FirstRows);
        }
    }
}

/// Puts `content` over the unfinished Home on screen. False when that Home is not the one shown (another
/// provider or layout, or a finished Home), so it has to be shown from scratch.
pub(crate) fn complete_home(ctx: &BridgeContext, ui: &CloudStream, content: &HomeContent) -> bool {
    let unfinished = {
        let session = ctx.session.borrow();
        let has_shelves = !session.home_shelves.is_empty();
        session.unfinished_home.clone().filter(|_| has_shelves)
    };
    let Some(unfinished) = unfinished.filter(|home| home.provider() == content.provider) else {
        return false;
    };
    if ui.get_home_layout() != content.layout {
        return false;
    }
    if content.shelves.is_empty() {
        // Stays unfinished, so a passed site check loads it again.
        tracing::warn!(provider = %content.provider, "Home could not be refreshed; the saved one stays");
        ui.global::<HomePreview>().set_loading(false);
        ui.set_app_notice(STALE_HOME_NOTICE.into());
        return true;
    }
    let saved = {
        let mut session = ctx.session.borrow_mut();
        session.unfinished_home = None;
        std::mem::take(&mut session.home_shelves)
    };
    let fresh = with_saved_rows(&saved, content);
    if content.layout == HomeLayout::LiveGuide {
        let is_same = is_same_home(&saved, &fresh);
        ctx.session.borrow_mut().home_shelves = fresh;
        if !is_same {
            show_guide(ctx, ui, &content.provider);
        }
    } else {
        refresh_shelves(ctx, ui, &saved, fresh);
        let is_last_run = matches!(unfinished, UnfinishedHome::LastRun(_));
        // The first rows started the banner already.
        if is_last_run || !has_preview(ctx, ui) {
            let shelves = ctx.session.borrow().home_shelves.clone();
            refresh_home_preview(ctx, ui, &content.provider, &shelves);
        }
    }
    report_home_shown(ctx, HomeSource::Fresh);
    true
}

fn has_preview(ctx: &BridgeContext, ui: &CloudStream) -> bool {
    ui.global::<HomePreview>().get_loading() || !ctx.session.borrow().home_preview.slides.is_empty()
}

/// The shelves of an answer that arrived while the viewer is elsewhere, with the saved titles of the
/// rows that could not be read; `None` when nothing could be read and the saved Home stays.
pub(crate) fn background_shelves(
    ctx: &BridgeContext,
    content: &HomeContent,
) -> Option<Vec<HomeShelf>> {
    let unfinished = ctx.session.borrow().unfinished_home.clone();
    if !unfinished.is_some_and(|home| home.provider() == content.provider) {
        return Some(content.shelves.clone());
    }
    if content.shelves.is_empty() {
        return None;
    }
    let saved = std::mem::take(&mut ctx.session.borrow_mut().home_shelves);
    if !saved.is_empty() || content.failed.is_empty() {
        return Some(with_saved_rows(&saved, content));
    }
    // Home was put away while the viewer is on another tab.
    let snapshot: Option<HomePageSnapshot> = ctx.services.page_cache.load(PageId::Home);
    let saved = snapshot.filter(|snap| snap.provider == content.provider);
    let saved = saved.map(|snap| snap.shelves).unwrap_or_default();
    Some(with_saved_rows(&saved, content))
}

/// The fresh shelves, with the saved ones of every row that could not be read.
fn with_saved_rows(saved: &[HomeShelf], content: &HomeContent) -> Vec<HomeShelf> {
    let mut shelves = Vec::with_capacity(content.shelves.len());
    let mut failed = content.failed.iter().peekable();
    let kept = |row: &FailedRow| {
        let entry = row.entry.clone();
        saved
            .iter()
            .filter(move |shelf| shelf.entry.name == entry)
            .cloned()
    };
    for (index, shelf) in content.shelves.iter().enumerate() {
        while let Some(row) = failed.next_if(|row| row.before <= index) {
            shelves.extend(kept(row));
        }
        shelves.push(shelf.clone());
    }
    shelves.extend(failed.flat_map(kept));
    shelves
}

fn is_same_home(saved: &[HomeShelf], fresh: &[HomeShelf]) -> bool {
    saved.len() == fresh.len()
        && saved
            .iter()
            .zip(fresh)
            .all(|(old, new)| is_same_shelf(old, new) && old.items == new.items)
}

/// The same shelf of the provider, whatever its titles are now. The row's own request is not
/// compared: some providers put today's date in it.
fn is_same_shelf(old: &HomeShelf, new: &HomeShelf) -> bool {
    old.title == new.title
        && old.section_index == new.section_index
        && old.entry.name == new.entry.name
}

fn refresh_shelves(
    ctx: &BridgeContext,
    ui: &CloudStream,
    saved: &[HomeShelf],
    fresh: Vec<HomeShelf>,
) {
    let model = ui.get_home_shelves();
    match model.as_any().downcast_ref::<VecModel<ShelfSection>>() {
        Some(rows) if rows.row_count() == saved.len() => {
            let offsets = ui.global::<HomeScroll>().get_row_x();
            let offsets = offsets.as_any().downcast_ref::<VecModel<f32>>();
            apply_shelves(rows, offsets, saved, &fresh);
        }
        _ => ui.set_home_shelves(shelves_from_sections(&fresh)),
    }
    let moved = |shelf: usize| {
        let old = saved.get(shelf)?;
        fresh.iter().position(|new| is_same_shelf(old, new))
    };
    follow_scroll(ctx, ui, moved);
    follow_focus(ctx, ui, moved);
    follow_expanded_shelf(ctx, ui, moved);
    ctx.session.borrow_mut().home_shelves = fresh;
    hydrate_poster_images(ctx, PosterKind::Shelf);
}

/// Turns the rows of `saved` into those of `fresh` with as few changes as possible. `offsets` is
/// each Home row's sideways scroll (0 is Continue watching, 1 + s is shelf s).
fn apply_shelves(
    rows: &VecModel<ShelfSection>,
    offsets: Option<&VecModel<f32>>,
    saved: &[HomeShelf],
    fresh: &[HomeShelf],
) {
    // The saved shelf behind each row now; `None` for a row that was just inserted.
    let mut behind: Vec<Option<&HomeShelf>> = saved.iter().map(Some).collect();
    for (index, shelf) in fresh.iter().enumerate() {
        let later = behind.iter().skip(index);
        let found = later
            .clone()
            .position(|old| old.is_some_and(|old| is_same_shelf(old, shelf)));
        let Some(gone) = found else {
            rows.insert(index, shelf_section(shelf));
            behind.insert(index, None);
            insert_offset(offsets, index + 1);
            continue;
        };
        for _ in 0..gone {
            remove_row(rows, offsets, index);
            behind.remove(index);
        }
        let old = behind.get(index).copied().flatten();
        if old.is_some_and(|old| collapsed_items(&old.items) != collapsed_items(&shelf.items)) {
            update_titles(rows, index, &shelf.items);
        }
    }
    while rows.row_count() > fresh.len() {
        remove_row(rows, offsets, fresh.len());
    }
}

fn remove_row(rows: &VecModel<ShelfSection>, offsets: Option<&VecModel<f32>>, index: usize) {
    rows.remove(index);
    if let Some(offsets) = offsets.filter(|offsets| offsets.row_count() > index + 1) {
        offsets.remove(index + 1);
    }
}

fn insert_offset(offsets: Option<&VecModel<f32>>, index: usize) {
    if let Some(offsets) = offsets.filter(|offsets| offsets.row_count() > index) {
        offsets.insert(index, 0.0);
    }
}

fn update_titles(rows: &VecModel<ShelfSection>, index: usize, titles: &[SearchResult]) {
    let Some(mut section) = rows.row_data(index) else {
        return;
    };
    let fresh = poster_rows_from_search(collapsed_items(titles));
    if let Some(tiles) = section
        .items
        .as_any()
        .downcast_ref::<VecModel<PosterItem>>()
    {
        update_tiles(tiles, fresh);
        return;
    }
    section.items = slint::ModelRc::new(VecModel::from(fresh));
    rows.set_row_data(index, section);
}

/// Changes only the tiles that differ; a poster that was on screen keeps its picture wherever it
/// moved to.
fn update_tiles(tiles: &VecModel<PosterItem>, fresh: Vec<PosterItem>) {
    let pictures: HashMap<SharedString, Image> = tiles
        .iter()
        .filter(|tile| tile.image.size().width > 0)
        .map(|tile| (tile.poster, tile.image))
        .collect();
    let count = fresh.len();
    for (index, mut tile) in fresh.into_iter().enumerate() {
        if let Some(picture) = pictures.get(&tile.poster) {
            tile.image = picture.clone();
        }
        match tiles.row_data(index) {
            Some(shown) if shown == tile => {}
            Some(_) => tiles.set_row_data(index, tile),
            None => tiles.push(tile),
        }
    }
    while tiles.row_count() > count {
        tiles.remove(count);
    }
}

/// The expanded shelf stays open where its shelf is now; it closes when the shelf is gone, or
/// moved while a page for its old place is on the way.
fn follow_expanded_shelf(
    ctx: &BridgeContext,
    ui: &CloudStream,
    moved: impl Fn(usize) -> Option<usize>,
) {
    let place = {
        let session = ctx.session.borrow();
        let expanded = session.home_expanded.as_ref();
        expanded.map(|state| (state.shelf_index, state.awaiting.is_some()))
    };
    let Some((old, is_waiting)) = place else {
        return;
    };
    match moved(old) {
        Some(new) if new == old => {}
        Some(new) if !is_waiting => {
            if let Some(state) = ctx.session.borrow_mut().home_expanded.as_mut() {
                state.shelf_index = new;
            }
            ui.global::<HomeExpanded>()
                .set_shelf_index(i32::try_from(new).unwrap_or(-1));
        }
        _ => close_expanded_shelf(ctx),
    }
}

/// What the viewer sees stays where it is when shelves above it came or went.
fn follow_scroll(ctx: &BridgeContext, ui: &CloudStream, moved: impl Fn(usize) -> Option<usize>) {
    let top = {
        let session = ctx.session.borrow();
        match &session.home_expanded {
            Some(expanded) => Some(expanded.shelf_index),
            None => top_home_shelf(ui, &session.viewports),
        }
    };
    let Some((old, new)) = top.and_then(|old| Some((old, moved(old)?))) else {
        return;
    };
    if old != new {
        #[allow(clippy::cast_precision_loss)] // A few dozen shelves.
        let shelves = old as f32 - new as f32;
        shift_home_scroll(ui, shelves * Pitches::of(ui).home_shelf);
    }
}

/// The remote's focus stays on its shelf when shelves above it came or went.
fn follow_focus(ctx: &BridgeContext, ui: &CloudStream, moved: impl Fn(usize) -> Option<usize>) {
    // Also tells the window where Home's rows are now.
    screen_rows(ui, FocusScreen::Home);
    let base = ui.get_shelf_row_base();
    let mut session = ctx.session.borrow_mut();
    let expanded = session
        .home_expanded
        .as_ref()
        .map(|state| state.shelf_index);
    let Some(grid) = session.focus.get_mut(&FocusScreen::Home) else {
        return;
    };
    let mut point = grid.point();
    let Ok(row) = usize::try_from(point.row - base) else {
        return; // on the banner, Continue watching or the top bar
    };
    // An expanded shelf takes one focus row per line of its grid.
    let old = expanded.map_or(row, |shelf| row.min(shelf));
    let Some(new) = moved(old).and_then(|new| i32::try_from(new + row - old).ok()) else {
        return;
    };
    if base + new == point.row {
        return;
    }
    point.row = base + new;
    grid.set(point);
    drop(session);
    if current_screen(ui) == Some(FocusScreen::Home) {
        ui.set_focus_row(point.row);
    }
}

#[cfg(test)]
#[path = "home_refresh_tests.rs"]
mod tests;
#[cfg(test)]
#[path = "home_refresh_window_tests.rs"]
mod window_tests;
