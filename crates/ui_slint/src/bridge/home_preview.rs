//! Featured title preview carousel at the top of Home (port of official CloudStream's
//! `HomeViewModel.preview` + `HomeScrollAdapter` + `HomeParentItemAdapterPreview`).
//!
//! Picks shuffled distinct titles from the active provider's Home shelves, loads `LoadDetails`
//! for the first 3 in the background (and lazily loads 1 more when the viewer reaches the end),
//! and hydrates HD 1280px backdrops (`ArtworkSize::Hero`) and 500px logos (`ArtworkSize::Logo`).

use app_services::{pick_preview_candidates, UiServices};
use core_model::{HomePageSection, LoadDetails, SearchResult};
use poster_artwork::{ArtworkRequest, ArtworkSize};
use slint::ComponentHandle;

use crate::background_work::spawn_work;
use crate::posters::string_model;
use crate::request_tickets::RequestKind;
use crate::text_sanitize::clean_display_text;
use crate::ui_events::UiEvent;
use crate::{CloudStream, HomePreview, PosterItem};

use super::bridge_context::BridgeContext;
use super::details_lifecycle::{ArtworkScopeSlot, ScopedArtworkGuard};
use super::details_loading::load_details;
use super::home_loading::HomeShelf;
use super::poster_hydrate::{artwork_headers, provider_referer, request_scoped_persistent};
use super::viewport_hydration::is_home_hero_in_view;

/// Number of featured titles loaded initially (matches official `HomeViewModel.kt:382`).
const INITIAL_PREVIEW_COUNT: usize = 3;
/// Maximum shuffled candidates kept per Home load for lazy paging.
const MAX_PREVIEW_CANDIDATES: usize = 12;
/// Maximum cast names shown in the Hero metadata line (matches `HomeParentItemAdapterPreview.kt:379`).
const MAX_PREVIEW_CAST: usize = 3;
/// Maximum genre chips shown in the Hero metadata row (matches `HomeParentItemAdapterPreview.kt:391`).
const MAX_PREVIEW_TAGS: usize = 6;

/// One loaded featured slide for the Home Hero carousel.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub(crate) struct HomePreviewItem {
    pub(crate) provider: String,
    pub(crate) url: String,
    pub(crate) fallback_title: String,
    pub(crate) fallback_poster: String,
    pub(crate) details: LoadDetails,
}

/// Background batch returned by the preview worker.
#[derive(Debug, Clone)]
pub(crate) struct HomePreviewBatch {
    pub(crate) provider: String,
    pub(crate) items: Vec<HomePreviewItem>,
    pub(crate) append: bool,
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
    pub(crate) artwork_scope: ArtworkScopeSlot,
}

/// Cancels any queued or in-flight Home hero backdrop/logo downloads.
pub(crate) fn cancel_home_preview_artwork(ctx: &BridgeContext) {
    let old_scope = ctx.session.borrow_mut().home_preview.artwork_scope.rotate();
    if let Some(scope) = old_scope {
        let _ = ctx.services.artwork.cancel_scope(scope);
    }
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
    preview.on_select_slide(move |index| select_preview_slide(&c, index));
}

/// Cancels any in-flight preview load and artwork downloads, and hides the hero.
pub(crate) fn clear_home_preview(ctx: &BridgeContext, ui: &CloudStream) {
    let old_scope = {
        let mut session = ctx.session.borrow_mut();
        session.tickets.cancel(RequestKind::HomePreview);
        let scope = session.home_preview.artwork_scope.rotate();
        session.home_preview = HomePreviewState::default();
        scope
    };
    if let Some(scope) = old_scope {
        let _ = ctx.services.artwork.cancel_scope(scope);
    }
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
    if provider.is_empty() || shelves.is_empty() {
        return;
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
        return;
    }
    let initial: Vec<SearchResult> = candidates
        .iter()
        .take(INITIAL_PREVIEW_COUNT)
        .cloned()
        .collect();
    let next_candidate = initial.len();
    {
        let mut session = ctx.session.borrow_mut();
        session.home_preview = HomePreviewState {
            provider: provider.to_owned(),
            candidates,
            next_candidate,
            slides: Vec::new(),
            current: 0,
            loading_more: false,
            artwork_scope: ArtworkScopeSlot::default(),
        };
    }
    ui.global::<HomePreview>().set_loading(true);
    spawn_preview_batch(ctx, provider.to_owned(), initial, false);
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
        session.home_preview.loading_more = false;
        if batch.append {
            session.home_preview.slides.extend(batch.items);
        } else {
            session.home_preview.slides = batch.items;
            session.home_preview.current = 0;
        }
    }
    render_current_slide(ctx, ui);
}

/// Steps the featured carousel by `delta` (-1 or +1) with wrap-around across loaded slides, and
/// lazily fetches the next candidate when approaching the end.
pub(crate) fn step_preview(ctx: &BridgeContext, delta: isize) {
    let Some(ui) = ctx.window() else {
        return;
    };
    let next_to_fetch = {
        let mut session = ctx.session.borrow_mut();
        let state = &mut session.home_preview;
        let len = state.slides.len();
        if len <= 1 {
            return;
        }
        let target = if delta < 0 {
            if state.current == 0 {
                len - 1
            } else {
                state.current - 1
            }
        } else {
            (state.current + 1) % len
        };
        if target == state.current {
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
    let title = if item.details.name.is_empty() {
        item.fallback_title
    } else {
        item.details.name
    };
    let poster = item
        .details
        .poster_url
        .filter(|u| !u.is_empty())
        .unwrap_or(item.fallback_poster);
    let card = PosterItem {
        title: clean_display_text(&title).into(),
        provider: item.provider.into(),
        url: item.url.clone().into(),
        media_key: item.url.into(),
        poster: poster.into(),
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
        let items = fetch_preview_items(&services, &provider, &candidates);
        sender.send(UiEvent::HomePreviewLoaded(
            ticket,
            HomePreviewBatch {
                provider,
                items,
                append,
            },
        ));
    });
}

fn fetch_preview_items(
    services: &UiServices,
    provider: &str,
    candidates: &[SearchResult],
) -> Vec<HomePreviewItem> {
    let mut loaded = Vec::with_capacity(candidates.len());
    for candidate in candidates {
        match services.catalog.details(provider, &candidate.url) {
            Ok(details) => loaded.push(HomePreviewItem {
                provider: provider.to_owned(),
                url: candidate.url.clone(),
                fallback_title: candidate.name.clone(),
                fallback_poster: candidate.poster_url.clone().unwrap_or_default(),
                details,
            }),
            Err(error) => {
                tracing::debug!(provider, %error, "skipped a Home preview title");
            }
        }
    }
    loaded
}

struct SlidePosition {
    index: usize,
    count: usize,
    has_more: bool,
}

/// Re-hydrates only the active featured slide's backdrop and logo (used when returning from the
/// video player after background artwork was suspended).
pub(crate) fn rehydrate_current_slide_artwork(ctx: &BridgeContext, ui: &CloudStream) {
    let current = {
        let session = ctx.session.borrow();
        let state = &session.home_preview;
        state
            .slides
            .get(state.current)
            .cloned()
            .map(|item| (item, state.current))
    };
    if let Some((item, index)) = current {
        hydrate_slide_artwork(ctx, ui, &item, index);
    }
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
    apply_slide_text(ui, &item, &pos);
    hydrate_slide_artwork(ctx, ui, &item, pos.index);
}

fn apply_slide_text(ui: &CloudStream, item: &HomePreviewItem, pos: &SlidePosition) {
    let details = &item.details;
    let title = clean_display_text(if details.name.is_empty() {
        &item.fallback_title
    } else {
        &details.name
    });
    let plot = details
        .plot
        .as_deref()
        .map(clean_display_text)
        .unwrap_or_default();

    let preview = ui.global::<HomePreview>();
    preview.set_loading(false);
    preview.set_has_item(true);
    preview.set_title(title.into());
    preview.set_plot(plot.into());
    apply_slide_metadata(&preview, details);
    preview.set_backdrop(slint::Image::default());
    preview.set_logo(slint::Image::default());
    preview.set_slide_index(i32::try_from(pos.index).unwrap_or(0));
    preview.set_slide_count(i32::try_from(pos.count).unwrap_or(0));
    preview.set_can_prev(pos.count > 1);
    preview.set_can_next(pos.count > 1 || pos.has_more);
}

fn apply_slide_metadata(preview: &HomePreview<'_>, details: &LoadDetails) {
    let (rating_text, rating_tone) = format_rating(details);
    let rating_score = format_rating_score(details);
    let year_text = details.year.map(|y| y.to_string()).unwrap_or_default();
    let duration_text = details
        .duration
        .filter(|d| *d > 0)
        .map(|d| format!("{d}m"))
        .unwrap_or_default();
    let content_rating = details
        .content_rating
        .as_deref()
        .map(clean_display_text)
        .unwrap_or_default();
    let tags = format_tags(details);
    let genres_text = format_genres_line(&tags);

    preview.set_rating_text(rating_text.into());
    preview.set_rating_score(rating_score.into());
    preview.set_rating_tone(rating_tone.into());
    preview.set_year_text(year_text.into());
    preview.set_content_rating(content_rating.into());
    preview.set_duration_text(duration_text.into());
    preview.set_cast_text(format_cast(details).into());
    preview.set_genres_text(genres_text.into());
    preview.set_tags(string_model(tags));
}

fn format_genres_line(tags: &[String]) -> String {
    let mut distinct: Vec<&str> = Vec::with_capacity(2);
    for tag in tags {
        let s = tag.as_str();
        if !distinct.contains(&s) {
            distinct.push(s);
            if distinct.len() == 2 {
                break;
            }
        }
    }
    distinct.join(" • ")
}

fn format_tags(details: &LoadDetails) -> Vec<String> {
    details
        .tags
        .iter()
        .flatten()
        .filter(|tag| !tag.trim().is_empty())
        .take(MAX_PREVIEW_TAGS)
        .map(|tag| clean_display_text(tag))
        .collect()
}

struct HeroImageTarget {
    size: ArtworkSize,
    slide_index: i32,
    title: slint::SharedString,
    guard: ScopedArtworkGuard,
}

fn slide_backdrop_url(item: &HomePreviewItem) -> Option<&str> {
    item.details
        .background_poster_url
        .as_deref()
        .filter(|u| !u.is_empty())
        .or_else(|| item.details.poster_url.as_deref().filter(|u| !u.is_empty()))
        .or_else(|| (!item.fallback_poster.is_empty()).then_some(item.fallback_poster.as_str()))
}

fn slide_artwork_headers(ctx: &BridgeContext, item: &HomePreviewItem) -> Vec<(String, String)> {
    let own: Vec<(String, String)> = item
        .details
        .poster_headers
        .iter()
        .flatten()
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    let referer = provider_referer(ctx, &item.provider);
    artwork_headers(&own, referer.as_deref())
}

fn hydrate_slide_artwork(
    ctx: &BridgeContext,
    ui: &CloudStream,
    item: &HomePreviewItem,
    slide_index: usize,
) {
    if !is_home_hero_in_view(ui, &ctx.session.borrow().viewports) {
        ctx.session.borrow_mut().viewports.home_hero_hydrated = false;
        return;
    }
    cancel_home_preview_artwork(ctx);
    let guard = ctx
        .session
        .borrow_mut()
        .home_preview
        .artwork_scope
        .guard(&ctx.services.artwork);
    ctx.session.borrow_mut().viewports.home_hero_hydrated = true;
    let headers = slide_artwork_headers(ctx, item);
    let title = ui.global::<HomePreview>().get_title();
    let idx = i32::try_from(slide_index).unwrap_or(0);
    if let Some(url) = slide_backdrop_url(item) {
        let target = HeroImageTarget {
            size: ArtworkSize::Hero,
            slide_index: idx,
            title: title.clone(),
            guard: guard.clone(),
        };
        hydrate_hero_image(ctx, url, headers.clone(), target);
    }
    if let Some(logo_url) = item.details.logo_url.as_deref().filter(|u| !u.is_empty()) {
        let target = HeroImageTarget {
            size: ArtworkSize::Logo,
            slide_index: idx,
            title,
            guard,
        };
        hydrate_hero_image(ctx, logo_url, headers, target);
    }
}

fn hydrate_hero_image(
    ctx: &BridgeContext,
    url: &str,
    headers: Vec<(String, String)>,
    target: HeroImageTarget,
) {
    let size = target.size;
    let request = ArtworkRequest {
        raw_url: url,
        size,
        headers,
    };
    request_scoped_persistent(ctx, request, target.guard, move |ui, image| {
        let preview = ui.global::<HomePreview>();
        if preview.get_slide_index() == target.slide_index && preview.get_title() == target.title {
            if size == ArtworkSize::Logo {
                preview.set_logo(image);
            } else {
                preview.set_backdrop(image);
            }
        }
    });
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

/// Formats the numeric score (`"8.5"`) for the cinema hero star rating.
pub(crate) fn format_rating_score(details: &LoadDetails) -> String {
    details
        .rating
        .filter(|r| *r > 0)
        .map(|r| f64::from(r) / 1000.0)
        .filter(|score| *score >= 0.1)
        .map(|score| format!("{score:.1}"))
        .unwrap_or_default()
}

/// Formats rating and tone matching official `HomeParentItemAdapterPreview.kt:348-365`:
/// red `< 5.0`, amber `< 8.0`, green `>= 8.0`.
pub(crate) fn format_rating(details: &LoadDetails) -> (String, &'static str) {
    let value = details
        .rating
        .filter(|r| *r > 0)
        .map(|r| f64::from(r) / 1000.0)
        .filter(|score| *score >= 0.1);
    let Some(score) = value else {
        return (String::new(), "mid");
    };
    let tone = if score < 5.0 {
        "low"
    } else if score < 8.0 {
        "mid"
    } else {
        "high"
    };
    (format!("Rating: {score:.1}"), tone)
}

fn format_cast(details: &LoadDetails) -> String {
    let names: Vec<String> = details
        .actors
        .iter()
        .map(|actor| clean_display_text(&actor.name))
        .filter(|name| !name.is_empty())
        .take(MAX_PREVIEW_CAST)
        .collect();
    if names.is_empty() {
        String::new()
    } else {
        format!("Cast: {}", names.join(", "))
    }
}

#[cfg(test)]
#[path = "home_preview_window_tests.rs"]
mod window_tests;
