//! Follows the source that plays for flaws only the player notices (no sound at all, or another
//! video than the title), and goes on to a better source or tells the viewer. The rule is
//! `flaw_watch`. Trailers and live channels are never left and never judged by their length: for
//! them the viewer is only told that there is no sound.

use app_services::{ExpectedLength, LinkHealth, PlaybackItem, SourceFlaw, WrongLength};
use playback_session::best_source;
use player_api::{PlaybackStatus, PlayerNotice};

use crate::feedback_text::{flaw_text, left_flaw_text, FlawOnScreen};
use crate::flaw_watch::ChosenBy;
use crate::CloudStream;

use super::bridge_context::BridgeContext;
use super::seek_source_preference::seek_policy;
use super::session::Session;
use super::source_picker::show_sources;
use super::stream_events::checks_of;
use super::stream_opening::{read_preferred_resolution, switch_to};

/// How long the film or episode `item` should be, as far as its title page knows. A series' own
/// runtime is not used for an episode: providers mean an episode, a season or all of it.
pub(crate) fn expected_length_of(
    session: &Session,
    item: &PlaybackItem,
    data: &str,
) -> ExpectedLength {
    let details = &session.details;
    if !item.kind.keeps_progress() || details.url != item.detail_url {
        return ExpectedLength::Any;
    }
    let row = session.episodes.iter().find(|row| row.data == data);
    let is_episode = row.is_some() || item.season.is_some() || item.episode.is_some();
    let runtime_minutes = if is_episode {
        row.and_then(|row| row.run_time_minutes)
    } else {
        details.extras.run_time_minutes
    };
    ExpectedLength::of_title(&details.media_type, is_episode, runtime_minutes)
}

/// Where the viewer is in the title: another source goes on there.
pub(crate) fn place_in_title(ctx: &BridgeContext, ui: &CloudStream) -> i64 {
    let position_ms = ui.get_position_ms() as i64;
    ctx.session.borrow().flaws.place(position_ms)
}

/// Looks at what the player says about the stream. Returns whether another source started: then
/// `status` is about a stream that is gone.
pub(crate) fn watch_flaws(
    ctx: &BridgeContext,
    ui: &CloudStream,
    status: &PlaybackStatus,
    notices: &[PlayerNotice],
) -> bool {
    let is_silent = notices.contains(&PlayerNotice::NoSound);
    let found = {
        let mut session = ctx.session.borrow_mut();
        session.flaws.playing(status.position_ms);
        let length = status.whole_length_ms();
        let wrong = length.and_then(|length| session.expected_length.judge(length));
        let found = session.flaws.found(is_silent, wrong);
        if let Some(flaw) = found {
            remember(&mut session, flaw);
        }
        found
    };
    let Some(flaw) = found else {
        return false;
    };
    tracing::info!(
        ?flaw,
        length_ms = status.duration_ms,
        "the source that plays is a bad choice"
    );
    if leave_flawed_source(ctx, ui) {
        return true;
    }
    show_sources(ctx);
    ui.set_notice(flaw_text(on_screen(ctx, flaw, status.duration_ms)).into());
    false
}

/// Goes on to a better source when the player found the playing one flawed and the app chose it.
/// Also called when a check result arrives, which may be about the first better one.
pub(crate) fn leave_flawed_source(ctx: &BridgeContext, ui: &CloudStream) -> bool {
    let Some((flaw, index)) = better_source(ctx) else {
        return false;
    };
    let start_ms = place_in_title(ctx, ui);
    let text = left_flaw_text(on_screen(ctx, flaw, ui.get_duration_ms() as i64));
    ctx.session.borrow_mut().flaws.leave();
    tracing::info!(?flaw, index, start_ms, "going on to a better source");
    ui.set_notice(text.into());
    switch_to(ctx, index, start_ms, ChosenBy::App);
    true
}

/// The playing stream's flaw and the place of the source to play instead, when there is one.
fn better_source(ctx: &BridgeContext) -> Option<(SourceFlaw, usize)> {
    let session = ctx.session.borrow();
    let flaw = session.flaws.flaw()?;
    let keeps_progress = |item: &PlaybackItem| item.kind.keeps_progress();
    if !session.target.as_ref().is_some_and(keeps_progress) {
        return None;
    }
    let links = session.sources_seen().links;
    let best = best_source(&links, read_preferred_resolution(ctx), seek_policy(ctx))?;
    let (link, health) = links.get(best)?;
    if !session
        .flaws
        .may_leave_for(health.as_ref().and_then(LinkHealth::flaw))
    {
        return None;
    }
    // The checks' own list may be a moment ahead of the one on screen.
    let index = session
        .links
        .iter()
        .position(|known| known.url == link.url)?;
    (index != session.selected).then_some((flaw, index))
}

/// Keeps the flaw for the rest of the video, whatever a later check says.
fn remember(session: &mut Session, flaw: SourceFlaw) {
    let playing = session.links.get(session.selected);
    if let Some(url) = playing.map(|link| link.url.clone()) {
        session.player_failures.record_flaw(&url, flaw);
        session.source_checks = checks_of(&session.sources_seen());
    }
}

/// What the viewer is told about.
fn on_screen(ctx: &BridgeContext, flaw: SourceFlaw, length_ms: i64) -> FlawOnScreen {
    let session = ctx.session.borrow();
    let is_episode = matches!(session.expected_length, ExpectedLength::Episode { .. });
    match (flaw, session.flaws.wrong_length()) {
        (SourceFlaw::WrongLength, Some(WrongLength::TooLong)) => FlawOnScreen::TooLong {
            length_ms,
            is_episode,
        },
        (SourceFlaw::WrongLength, _) => FlawOnScreen::TooShort {
            length_ms,
            is_episode,
        },
        (SourceFlaw::NoSound, _) => FlawOnScreen::NoSound,
    }
}

#[cfg(test)]
#[path = "source_flaws_window_tests.rs"]
mod window_tests;
