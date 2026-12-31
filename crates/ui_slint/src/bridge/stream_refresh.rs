//! Refreshes the playing title's streams while the current stream continues playing.

use playback_session::{CheckedOpen, OpenProgress, RefreshRequest};

use crate::background_work::{spawn_work, UiSender};
use crate::ui_events::UiEvent;

use super::bridge_context::BridgeContext;
use super::cloudflare_callbacks::forget_skipped_checks;
use super::player_exit::leave_playback_cloudflare_quiet;
use super::stream_opening::{build_refresh_job, OpenJob, PlayingNow};

/// The viewer's Refresh: sites whose check they skipped a moment ago get a new try too.
pub(crate) fn refresh_playing(ctx: &BridgeContext) {
    forget_skipped_checks(ctx);
    refetch_sources(ctx);
}

/// Searches the playing title's streams again while the current one keeps playing.
pub(crate) fn refetch_sources(ctx: &BridgeContext) {
    ctx.session.borrow_mut().playback_plugin_parker.cancel();
    leave_playback_cloudflare_quiet(ctx);
    let (job, playing_link) = build_refresh_job(ctx);
    if let Some(ui) = ctx.window() {
        ui.set_sources_loading(true);
        ui.set_sources_status("Refreshing sources…".into());
        ui.set_focus_sources(false);
        ui.set_focus_subtitles(false);
    }
    let sender = ctx.sender();
    spawn_work("refresh-sources", move || {
        run_refresh_job(&job, playing_link, &sender);
    });
}

fn run_refresh_job(job: &OpenJob, playing: Option<PlayingNow>, sender: &UiSender) {
    let ticket = job.ticket;
    let on_progress = |progress: OpenProgress| sender.send(UiEvent::OpenProgress(ticket, progress));
    let on_update = |open: &CheckedOpen| sender.send(UiEvent::OpenUpdate(ticket, open.clone()));
    let request = RefreshRequest {
        streams: &job.services.streams,
        provider: &job.item.provider,
        data: &job.data,
        media_key: &job.item.media_key,
        playing_link: playing.as_ref().map(|now| &now.link),
        playing_seek: playing.as_ref().map(|now| now.seek).unwrap_or_default(),
        playing_decoding: playing.as_ref().map(|now| now.decoding).unwrap_or_default(),
        playing_flaw: playing.as_ref().and_then(|now| now.flaw),
        expected_length: job.expected_length,
        cache: Some(&job.services.title_cache),
        live: &job.live,
        control: &job.control,
        on_progress: &on_progress,
        on_update: &on_update,
    };
    match playback_session::refresh_sources(request) {
        Ok(opened) => sender.send(UiEvent::OpenUpdate(ticket, opened)),
        Err(error) => sender.notice(format!("Refresh failed: {error}")),
    }
    sender.send(UiEvent::OpenFinished(ticket));
}
