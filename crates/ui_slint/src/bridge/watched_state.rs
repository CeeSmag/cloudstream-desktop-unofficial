//! The open title page after the player: what was watched there changes its Play / Resume button
//! and the episodes' progress bars and watched marks, and nothing else on it (season, language
//! group, range, order, scroll place and pictures stay as they are).
//!
//! Everything is read from the database, on a worker; the provider is not asked again.
//! `PlaybackService::stop` returns once the last place is on the disk, and the read starts after
//! it. The answer carries a `WatchedState` ticket, which another title page or a later visit to
//! the player makes stale.

use app_services::{ServiceError, UiServices};

use crate::background_work::spawn_work;
use crate::dub_groups::rows_of_group;
use crate::request_tickets::RequestKind;
use crate::ui_events::{EpisodeRow, UiEvent};
use crate::CloudStream;

use super::bridge_context::BridgeContext;
use super::details_page::{mark_watched, resume_place, ResumePlace};
use super::details_view::show_watched_marks;
use super::focus_navigation::keep_details_button;
use super::focus_screens::DetailsButtons;
use super::session::DetailsTarget;

/// What the database says now about the title of the open page.
#[derive(Debug)]
pub(crate) struct WatchedState {
    /// Every episode of every language group, in the provider's order, with new marks.
    episodes: Vec<EpisodeRow>,
    resume: ResumePlace,
}

/// Reads in the background what was watched of the title whose page is open. Playback must have
/// been stopped before, so its last place is stored.
pub(crate) fn reload_watched_state(ctx: &BridgeContext) {
    let (target, episodes) = {
        let session = ctx.session.borrow();
        (session.details.clone(), session.all_episodes.clone())
    };
    if target.url.is_empty() {
        return; // no title page under the player
    }
    let ticket = ctx.issue_ticket(RequestKind::WatchedState);
    let services = ctx.owned_services();
    let sender = ctx.sender();
    spawn_work("watched-state", move || {
        match read_watched_state(&services, &target, episodes) {
            Ok(state) => sender.send(UiEvent::WatchedStateRead(ticket, Box::new(state))),
            Err(error) => {
                tracing::warn!(%error, "could not read what was watched; the title page keeps its marks");
            }
        }
    });
}

fn read_watched_state(
    services: &UiServices,
    target: &DetailsTarget,
    mut episodes: Vec<EpisodeRow>,
) -> Result<WatchedState, ServiceError> {
    let library = &services.library;
    let progress = library.show_progress(&target.provider, &target.url)?;
    let pointer = library.resume_pointer(&target.provider, &target.url)?;
    mark_watched(&mut episodes, &progress, pointer.as_ref());
    let resume = resume_place(services, pointer, &episodes);
    Ok(WatchedState { episodes, resume })
}

/// Shows `state` on the open title page.
pub(crate) fn show_watched_state(ctx: &BridgeContext, ui: &CloudStream, state: WatchedState) {
    let WatchedState { episodes, resume } = state;
    tracing::debug!(resume = %resume.label, "the title page follows what was watched");
    let buttons_before = DetailsButtons::of(ui);
    ui.set_resume_label(resume.label.into());
    ui.set_details_resume_key(resume.media_key.clone().unwrap_or_default().into());
    {
        let mut session = ctx.session.borrow_mut();
        session.episodes = match session.details.dub {
            Some(dub) => rows_of_group(&episodes, dub),
            None => episodes.clone(),
        };
        session.all_episodes = episodes;
        session.details.resume_media_key = resume.media_key;
        session.details.resume_target = resume.target;
    }
    show_watched_marks(ctx, ui);
    keep_details_button(ctx, ui, buttons_before);
}

#[cfg(test)]
#[path = "watched_state_window_tests.rs"]
mod window_tests;
