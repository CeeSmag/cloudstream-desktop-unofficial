//! Featured title preview carousel at the top of Home (port of official CloudStream's
//! `HomeViewModel.preview` + `HomeScrollAdapter` + `HomeParentItemAdapterPreview`).
//!
//! Picks shuffled distinct titles from the active provider's Home shelves, loads `LoadDetails`
//! for the first 3 in the background (and lazily loads 1 more when the viewer reaches the end),
//! and hydrates HD 1280px backdrops (`ArtworkSize::Hero`) and 500px logos (`ArtworkSize::Logo`).

use app_services::{pick_preview_candidates, UiServices};
use core_model::{HomePageSection, SearchResult};
use slint::ComponentHandle;

use crate::background_work::spawn_work;
use crate::posters::string_model;
use crate::request_tickets::RequestKind;
use crate::ui_events::UiEvent;
use crate::{CloudStream, HomePreview, PosterItem};

use super::bridge_context::BridgeContext;
use super::details_loading::load_details;
use super::home_hero_surface::{hide_hero_pictures, show_hero_pictures};
use super::home_loading::HomeShelf;
use super::home_preview_item::HomePreviewItem;
use super::layer_suspend::save_home;
use super::viewport_hydration::is_home_hero_in_view;

/// Number of featured titles loaded initially (matches official `HomeViewModel.kt:382`).
const INITIAL_PREVIEW_COUNT: usize = 3;
/// Maximum shuffled candidates kept per Home load for lazy paging.
const MAX_PREVIEW_CANDIDATES: usize = 12;
/// Background batch returned by the preview worker.
#[derive(Debug, Clone)]
pub(crate) struct HomePreviewBatch {
    pub(crate) provider: String,
    pub(crate) items: Vec<HomePreviewItem>,
    pub(crate) append: bool,
    /// No more titles of this request follow.
    pub(crate) is_last: bool,
}

/// UI-thread state for the Home featured hero carousel.
#[derive(Debug, Default)]
pub(crate) struct HomePreviewState {
    pub(crate) provider: String,
    pub(crate) candidates: Vec<SearchResult>,
    pub(crate) next_candidate: usize,
    pub(crate) slides: Vec<HomePreviewItem>,
    pub(crate) current: usize,
    pub(crate) loading_more: bool,
}

/// Wires the `HomePreview` global's callbacks.
pub(crate) fn wire_home_preview(ctx: &BridgeContext, ui: &CloudStream) {
    let preview = ui.global::<HomePreview>();
    let c = ctx.clone();
    preview.on_open_current(move || open_current_preview(&c));
    let c = ctx.clone();
    preview.on_prev(move || step_preview(&c, -1));
    let c = ctx.clone();
    preview.on_next(move || step_preview(&c, 1));
    let c = ctx.clone();
    preview.on_advance(move || advance_preview(&c));
    let c = ctx.clone();
    preview.on_select_slide(move |index| select_preview_slide(&c, index));
}

/// Cancels any in-flight preview load and artwork downloads, and hides the hero.
pub(crate) fn clear_home_preview(ctx: &BridgeContext, ui: &CloudStream) {
    {
        let mut session = ctx.session.borrow_mut();
        session.tickets.cancel(RequestKind::HomePreview);
        session.home_preview = HomePreviewState::default();
    }
    hide_hero_pictures(ctx);
    reset_preview_global(ui);
}

/// Starts loading featured Hero items from `shelves` for `provider`.
pub(crate) fn start_home_preview(
    ctx: &BridgeContext,
    ui: &CloudStream,
    provider: &str,
    shelves: &[HomeShelf],
) {
    clear_home_preview(ctx, ui);
    if begin_preview(ctx, provider, shelves) {
        ui.global::<HomePreview>().set_loading(true);
    }
}

/// Loads new featured titles while the ones on screen stay until the first new one is here.
pub(crate) fn refresh_home_preview(
    ctx: &BridgeContext,
    ui: &CloudStream,
    provider: &str,
    shelves: &[HomeShelf],
) {
    if ctx.session.borrow().home_preview.slides.is_empty() {
        start_home_preview(ctx, ui, provider, shelves);
    } else {
        begin_preview(ctx, provider, shelves);
    }
}

/// Picks the featured titles and loads the first of them; false when there are none. The slides
/// shown so far stay until the answer.
fn begin_preview(ctx: &BridgeContext, provider: &str, shelves: &[HomeShelf]) -> bool {
    if provider.is_empty() || shelves.is_empty() {
        return false;
    }
    let sections: Vec<HomePageSection> = shelves
        .iter()
        .map(|shelf| HomePageSection {
            name: shelf.title.clone(),
            list: shelf.items.clone(),
            is_horizontal_images: false,
        })
        .collect();
    let seed = u64::try_from(ctx.services.clock.now_ms()).unwrap_or(0);
    let candidates = pick_preview_candidates(&sections, seed, MAX_PREVIEW_CANDIDATES);
    if candidates.is_empty() {
        return false;
    }
    let initial: Vec<SearchResult> = candidates
        .iter()
        .take(INITIAL_PREVIEW_COUNT)
        .cloned()
        .collect();
    {
        let mut session = ctx.session.borrow_mut();
        let state = &mut session.home_preview;
        state.provider = provider.to_owned();
        state.candidates = candidates;
        state.next_candidate = initial.len();
        // Stepping through the old slides may not ask for more meanwhile: it would replace this
        // request.
        state.loading_more = true;
    }
    spawn_preview_batch(ctx, provider.to_owned(), initial, false);
    true
}

/// Applies a completed preview batch (ticket was already validated by `event_dispatch`).
pub(crate) fn show_home_preview_loaded(
    ctx: &BridgeContext,
    ui: &CloudStream,
    batch: HomePreviewBatch,
) {
    {
        let mut session = ctx.session.borrow_mut();
        if session.home_preview.provider != batch.provider {
            return;
        }
        session.home_preview.loading_more = !batch.is_last;
        if batch.append {
            session.home_preview.slides.extend(batch.items);
        } else if !batch.items.is_empty() {
            session.home_preview.slides = batch.items;
            session.home_preview.current = 0;
        }
    }
    render_current_slide(ctx, ui);
    if batch.is_last {
        save_home(ctx, ui);
    }
}

/// Steps the featured carousel by `delta` (-1 or +1) with wrap-around across loaded slides, and
/// lazily fetches the next candidate when approaching the end.
pub(crate) fn step_preview(ctx: &BridgeContext, delta: isize) {
    let Some(ui) = ctx.window() else {
        return;
    };
    if !turn_slide(ctx, &ui, delta) {
        return;
    }
    let next_to_fetch = take_next_candidate_if_near_end(&mut ctx.session.borrow_mut().home_preview);
    if let Some((provider, candidate)) = next_to_fetch {
        spawn_preview_batch(ctx, provider, vec![candidate], true);
    }
}

/// Turns to the next slide on its own: only through the slides already loaded, and only while the
/// viewer can see the banner.
pub(crate) fn advance_preview(ctx: &BridgeContext) {
    let Some(ui) = ctx.window() else {
        return;
    };
    let is_seen = is_home_hero_in_view(&ui, &ctx.session.borrow().viewports);
    if is_seen && !ui.window().is_minimized() {
        turn_slide(ctx, &ui, 1);
    }
}

/// Shows the slide `delta` away, wrapping around; false when there is no other one.
fn turn_slide(ctx: &BridgeContext, ui: &CloudStream, delta: isize) -> bool {
    {
        let mut session = ctx.session.borrow_mut();
        let state = &mut session.home_preview;
        let len = state.slides.len();
        if len <= 1 {
            return false;
        }
        state.current = if delta < 0 {
            state.current.checked_sub(1).unwrap_or(len - 1)
        } else {
            (state.current + 1) % len
        };
    }
    render_current_slide(ctx, ui);
    true
}

/// Jumps directly to a loaded featured slide by index (indicator bar click).
pub(crate) fn select_preview_slide(ctx: &BridgeContext, index: i32) {
    let Ok(target) = usize::try_from(index) else {
        return;
    };
    let Some(ui) = ctx.window() else {
        return;
    };
    let next_to_fetch = {
        let mut session = ctx.session.borrow_mut();
        let state = &mut session.home_preview;
        if target >= state.slides.len() || target == state.current {
            return;
        }
        state.current = target;
        take_next_candidate_if_near_end(state)
    };
    render_current_slide(ctx, &ui);
    if let Some((provider, candidate)) = next_to_fetch {
        spawn_preview_batch(ctx, provider, vec![candidate], true);
    }
}

fn take_next_candidate_if_near_end(state: &mut HomePreviewState) -> Option<(String, SearchResult)> {
    if state.loading_more || state.current + 1 < state.slides.len() {
        return None;
    }
    let candidate = state.candidates.get(state.next_candidate)?.clone();
    state.next_candidate += 1;
    state.loading_more = true;
    Some((state.provider.clone(), candidate))
}

fn open_current_preview(ctx: &BridgeContext) {
    let item = {
        let session = ctx.session.borrow();
        let state = &session.home_preview;
        state.slides.get(state.current).cloned()
    };
    let Some(item) = item else {
        return;
    };
    let card = PosterItem {
        title: item.title.into(),
        provider: item.provider.into(),
        url: item.url.clone().into(),
        media_key: item.url.into(),
        poster: item.poster.into(),
        ..PosterItem::default()
    };
    load_details(ctx, &card);
}

fn spawn_preview_batch(
    ctx: &BridgeContext,
    provider: String,
    candidates: Vec<SearchResult>,
    append: bool,
) {
    let ticket = ctx.issue_ticket(RequestKind::HomePreview);
    let services = ctx.owned_services();
    let sender = ctx.sender();
    spawn_work("home-preview", move || {
        let mut appends = append;
        let mut titles = candidates.iter().peekable();
        while let Some(candidate) = titles.next() {
            let slide = load_slide(&services, &provider, candidate);
            let is_last = titles.peek().is_none();
            // Each title shows as soon as it is here; one that could not be read is left out.
            if slide.is_none() && !is_last {
                continue;
            }
            let batch = HomePreviewBatch {
                provider: provider.clone(),
                items: slide.into_iter().collect(),
                append: appends,
                is_last,
            };
            appends = appends || !batch.items.is_empty();
            sender.send(UiEvent::HomePreviewLoaded(ticket, batch));
        }
    });
}

fn load_slide(
    services: &UiServices,
    provider: &str,
    candidate: &SearchResult,
) -> Option<HomePreviewItem> {
    match services.catalog.details(provider, &candidate.url) {
        Ok(details) => Some(HomePreviewItem::new(provider, candidate, details)),
        Err(error) => {
            tracing::debug!(provider, %error, "skipped a Home preview title");
            None
        }
    }
}

struct SlidePosition {
    index: usize,
    count: usize,
    has_more: bool,
}

pub(crate) fn render_current_slide(ctx: &BridgeContext, ui: &CloudStream) {
    let snapshot = {
        let session = ctx.session.borrow();
        let state = &session.home_preview;
        let item = state.slides.get(state.current).cloned();
        let pos = SlidePosition {
            index: state.current,
            count: state.slides.len(),
            has_more: state.next_candidate < state.candidates.len(),
        };
        (item, pos)
    };
    let (Some(item), pos) = snapshot else {
        reset_preview_global(ui);
        return;
    };
    apply_slide_text(ui, item, &pos);
    show_hero_pictures(ctx);
}

fn apply_slide_text(ui: &CloudStream, item: HomePreviewItem, pos: &SlidePosition) {
    let preview = ui.global::<HomePreview>();
    preview.set_loading(false);
    preview.set_has_item(true);
    preview.set_title(item.title.into());
    preview.set_plot(item.plot.into());
    preview.set_rating_text(item.rating_text.into());
    preview.set_rating_score(item.rating_score.into());
    preview.set_rating_tone(item.rating_tone.into());
    preview.set_year_text(item.year_text.into());
    preview.set_content_rating(item.content_rating.into());
    preview.set_duration_text(item.duration_text.into());
    preview.set_cast_text(item.cast_text.into());
    preview.set_genres_text(item.genres_text.into());
    preview.set_tags(string_model(item.tags));
    preview.set_backdrop(slint::Image::default());
    preview.set_logo(slint::Image::default());
    preview.set_slide_index(i32::try_from(pos.index).unwrap_or(0));
    preview.set_slide_count(i32::try_from(pos.count).unwrap_or(0));
    preview.set_can_prev(pos.count > 1);
    preview.set_can_next(pos.count > 1 || pos.has_more);
}

fn reset_preview_global(ui: &CloudStream) {
    let preview = ui.global::<HomePreview>();
    preview.set_loading(false);
    preview.set_has_item(false);
    preview.set_title("".into());
    preview.set_plot("".into());
    preview.set_rating_text("".into());
    preview.set_rating_score("".into());
    preview.set_rating_tone("mid".into());
    preview.set_year_text("".into());
    preview.set_content_rating("".into());
    preview.set_duration_text("".into());
    preview.set_cast_text("".into());
    preview.set_genres_text("".into());
    preview.set_tags(string_model(std::iter::empty()));
    preview.set_backdrop(slint::Image::default());
    preview.set_logo(slint::Image::default());
    preview.set_slide_index(0);
    preview.set_slide_count(0);
    preview.set_can_prev(false);
    preview.set_can_next(false);
}

#[cfg(test)]
#[path = "home_preview_window_tests.rs"]
mod window_tests;
