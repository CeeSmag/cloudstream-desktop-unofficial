//! Opens a video: search and check its streams, play one, refresh or switch the source.

use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use app_services::{
    full_label, ExpectedLength, PlaybackItem, PlaybackKind, PreferredResolution, SourceFlaw,
    StreamSelection, UiServices,
};
use playback_session::{
    run_open, title_key, CheckedOpen, LiveSources, OpenControl, OpenProgress, OpenRequest,
};

use crate::background_work::{spawn_work, UiSender};
use crate::feedback_text::{source_text, PickedBy};
use crate::flaw_watch::ChosenBy;
use crate::from_start_plan::{start_plan, StartPlan};
use crate::request_tickets::{RequestKind, Ticket};
use crate::source_menu::SourceFilter;
use crate::ui_events::UiEvent;
use crate::CloudStream;

use super::bridge_context::BridgeContext;
use super::player_feedback::{show_feedback, show_from_start_feedback};
use super::player_polling::{clear_video_frame, reset_tracks_ui, sync_subtitles_indicator};
use super::seek_source_preference::seek_policy;
use super::smoother_switch::withdraw_offer;
use super::source_flaws::{expected_length_of, place_in_title};
use super::source_picker::show_sources;
use super::subtitle_delivery::{DeliveryRequest, SubtitleDeliveryHandle};
use super::subtitle_online_setting::finds_by_itself;

/// The stream playing when its sources are refreshed, and whether it can skip ahead.
pub(crate) struct PlayingNow {
    pub(crate) link: core_model::PlayableLink,
    pub(crate) seek: app_services::SeekSupport,
    pub(crate) decoding: app_services::Decoding,
    pub(crate) flaw: Option<SourceFlaw>,
}

/// What a worker needs to open or refresh one video.
pub(crate) struct OpenJob {
    pub(crate) ticket: Ticket,
    pub(crate) services: UiServices,
    pub(crate) item: PlaybackItem,
    pub(crate) data: String,
    pub(crate) control: OpenControl,
    pub(crate) live: LiveSources,
    pub(crate) preferred_resolution: PreferredResolution,
    pub(crate) seek_policy: playback_session::SeekPolicy,
    pub(crate) expected_length: ExpectedLength,
}

/// Starts finding streams for `item` (`data` is the provider's episode or movie payload);
/// `shown_title` is what the player shows (the item keeps the show's own title for the history).
pub(crate) fn begin_open(ctx: &BridgeContext, item: PlaybackItem, data: String, shown_title: &str) {
    if !ready_player(ctx) {
        return;
    }
    claim_title_caches(ctx, &item);
    let preferred_resolution = read_preferred_resolution(ctx);
    let (control, live, ticket) = open_session_ui(ctx, &item, &data, shown_title);
    let job = OpenJob {
        ticket,
        services: ctx.owned_services(),
        item,
        data,
        control,
        live,
        preferred_resolution,
        seek_policy: seek_policy(ctx),
        expected_length: ctx.session.borrow().expected_length,
    };
    let sender = ctx.sender();
    spawn_work("open-streams", move || run_open_job(&job, &sender));
}

/// Whether there is a player to open a video in (says why not when there is none), with the
/// cache limits for watching applied.
pub(crate) fn ready_player(ctx: &BridgeContext) -> bool {
    let Some(playback) = &ctx.services.playback else {
        let problem = ctx.services.player_problem.clone();
        ctx.sender()
            .notice(problem.unwrap_or_else(|| "no player".into()));
        return false;
    };
    apply_watching_cache(ctx, playback);
    true
}

/// Makes `item` the video being opened and shows the opening panel; returns its open handles.
pub(crate) fn open_session_ui(
    ctx: &BridgeContext,
    item: &PlaybackItem,
    data: &str,
    shown_title: &str,
) -> (OpenControl, LiveSources, Ticket) {
    super::player_exit::cancel_player_release(ctx);
    super::direct_video::prepare_player(ctx);
    let preferred_resolution = read_preferred_resolution(ctx);
    let opened = prepare_open_session(ctx, item, data, preferred_resolution);
    if let Some(ui) = ctx.window() {
        clear_video_frame(ctx, &ui);
        // The menus of the video before would stay until the new one has tracks.
        reset_tracks_ui(ctx, &ui);
        withdraw_offer(&ui);
        show_opening_started(&ui, shown_title);
        sync_subtitles_indicator(ctx, &ui);
    }
    opened
}

fn prepare_open_session(
    ctx: &BridgeContext,
    item: &PlaybackItem,
    data: &str,
    preferred_resolution: PreferredResolution,
) -> (OpenControl, LiveSources, Ticket) {
    let mut session = ctx.session.borrow_mut();
    // The video opened before stops searching and checking; its answers are dropped.
    session.control.cancel_open();
    let ticket = session.tickets.issue(RequestKind::Open);
    session.open_ticket = Some(ticket);
    session.control = OpenControl::default();
    if item.kind.is_live() {
        // A channel starts on its first working source; the rest are still checked and listed.
        session.control.skip.store(true, Ordering::SeqCst);
    }
    session.live = LiveSources::new();
    session.target = Some(item.clone());
    session.episode_data = data.to_owned();
    session.links.clear();
    session.selected = 0;
    session.watch.reset();
    session.source_filter = SourceFilter::for_preferred(preferred_resolution);
    session.reset_for_new_open();
    session.expected_length = expected_length_of(&session, item, data);
    session.subtitle_delivery = start_subtitle_delivery(ctx, item, ticket, HashSet::new());
    (session.control.clone(), session.live.clone(), ticket)
}

/// Drops other titles' source/subtitle files when advancing inside Layer 4.
fn claim_title_caches(ctx: &BridgeContext, item: &PlaybackItem) {
    let key = title_key(&item.provider, &item.media_key);
    let _ = ctx.services.title_cache.keep_only(&key);
    ctx.services.subtitles.keep_only_title(&key);
}

/// Starts background subtitle downloading/caching for `item` under `ticket`; `None` when the
/// viewer chose no subtitle language (downloads are off).
pub(crate) fn start_subtitle_delivery(
    ctx: &BridgeContext,
    item: &PlaybackItem,
    ticket: Ticket,
    already_delivered: HashSet<String>,
) -> Option<SubtitleDeliveryHandle> {
    let preferred = ctx
        .services
        .settings
        .preferred_subtitles()
        .unwrap_or_else(|error| {
            tracing::warn!(%error, "cannot read preferred subtitle languages");
            Vec::new()
        });
    if preferred.is_empty() {
        tracing::info!(provider = %item.provider, "subtitle downloads are off: no preferred language");
        return None;
    }
    tracing::debug!(provider = %item.provider, languages = preferred.len(), "starting subtitle downloads");
    let delivery = SubtitleDeliveryHandle::start(DeliveryRequest {
        loader: Arc::clone(&ctx.services.subtitle_loader),
        title_key: title_key(&item.provider, &item.media_key),
        preferred,
        already_delivered,
        ticket,
        sender: ctx.sender(),
    });
    if finds_by_itself(ctx) {
        delivery.keep_room_for_missing();
    }
    Some(delivery)
}

/// The opening panel starts empty: nothing found, nothing to play yet.
fn show_opening_started(ui: &CloudStream, shown_title: &str) {
    ui.set_open_busy(true);
    ui.set_open_title("Finding sources…".into());
    ui.set_open_status("".into());
    ui.set_open_fraction(0.0);
    ui.set_can_skip_checks(false);
    ui.set_sources_loading(true);
    ui.set_sources_status("Finding sources…".into());
    ui.set_focus_sources(false);
    ui.set_focus_subtitles(false);
    ui.set_player_title(shown_title.into());
}

fn run_open_job(job: &OpenJob, sender: &UiSender) {
    let ticket = job.ticket;
    let ready_sent = AtomicBool::new(false);
    let on_progress = |progress: OpenProgress| sender.send(UiEvent::OpenProgress(ticket, progress));
    let on_update = |open: &CheckedOpen| {
        job.live.publish(open.clone());
        sender.send(UiEvent::OpenUpdate(ticket, open.clone()));
    };
    let on_ready = |index: usize| {
        if !ready_sent.swap(true, Ordering::SeqCst) {
            sender.send(UiEvent::OpenReady(ticket, index));
        }
    };
    let request = OpenRequest {
        streams: &job.services.streams,
        provider: &job.item.provider,
        data: &job.data,
        media_key: &job.item.media_key,
        cache: Some(&job.services.title_cache),
        preferred_resolution: job.preferred_resolution,
        seek_policy: job.seek_policy,
        expected_length: job.expected_length,
        on_progress: &on_progress,
        on_update: &on_update,
        on_ready: &on_ready,
        control: &job.control,
    };
    match run_open(request) {
        Ok(opened) => {
            sender.send(UiEvent::OpenUpdate(ticket, opened.clone()));
            match opened.play_index {
                Some(index) => on_ready(index),
                None if !ready_sent.load(Ordering::SeqCst) => {
                    sender.send(UiEvent::OpenFailed(ticket, "no working streams".into()));
                }
                None => {}
            }
        }
        Err(error) => sender.send(UiEvent::OpenFailed(ticket, error.to_string())),
    }
    sender.send(UiEvent::OpenFinished(ticket));
}

/// New ticket, control, and subtitle delivery handle so the still-running open cannot race refresh.
pub(crate) fn build_refresh_job(ctx: &BridgeContext) -> (OpenJob, Option<PlayingNow>) {
    let mut session = ctx.session.borrow_mut();
    let (control, ticket) = session.begin_source_refresh();
    let playing_link = session
        .links
        .get(session.selected)
        .cloned()
        .map(|link| PlayingNow {
            link,
            seek: session.seek_of(session.selected),
            decoding: session.decoding_of(session.selected),
            flaw: session.flaw_of(session.selected),
        });
    let item = session
        .target
        .clone()
        .unwrap_or_else(|| empty_item(&session.details.provider));
    let delivery =
        start_subtitle_delivery(ctx, &item, ticket, session.delivered_subtitle_urls.clone());
    if let Some(delivery) = &delivery {
        delivery.submit(&session.provider_subtitles);
    }
    session.subtitle_delivery = delivery;
    session.look_for_subtitles_again();
    let job = OpenJob {
        ticket,
        services: ctx.owned_services(),
        item,
        data: session.episode_data.clone(),
        control,
        live: session.live.clone(),
        preferred_resolution: read_preferred_resolution(ctx),
        seek_policy: seek_policy(ctx),
        expected_length: session.expected_length,
    };
    (job, playing_link)
}

pub(crate) fn read_preferred_resolution(ctx: &BridgeContext) -> PreferredResolution {
    ctx.services
        .settings
        .preferred_resolution()
        .unwrap_or_else(|error| {
            tracing::warn!(%error, "could not read preferred resolution; using default");
            PreferredResolution::default()
        })
}

fn empty_item(provider: &str) -> PlaybackItem {
    PlaybackItem {
        provider: provider.to_owned(),
        title: String::new(),
        media_key: String::new(),
        detail_url: String::new(),
        poster_url: None,
        season: None,
        episode: None,
        next_episode: None,
        kind: PlaybackKind::Title,
    }
}

/// Plays stream `index` of the open list where `plan` says; `is_reopened` when it is the one that
/// just broke off, so the player keeps what the viewer chose for it.
pub(crate) fn play_stream(
    ctx: &BridgeContext,
    index: usize,
    plan: StartPlan,
    is_reopened: bool,
) -> Result<(), String> {
    let Some(playback) = &ctx.services.playback else {
        return Err("no player".into());
    };
    let (item, link, subtitles, expected_length) = {
        let session = ctx.session.borrow();
        let item = session.target.clone().ok_or("nothing is open")?;
        let link = session
            .links
            .get(index)
            .cloned()
            .ok_or("that source is gone")?;
        let subtitles = session.ready_subtitles.clone();
        (item, link, subtitles, session.expected_length)
    };
    let stream = StreamSelection {
        link: &link,
        subtitles: &subtitles,
        start_position_ms: plan.start_ms(),
        seeking: plan.seeking(),
        expected_length,
        is_reopened,
    };
    playback
        .start_at(item, &stream)
        .map_err(|error| error.to_string())?;
    if !is_reopened {
        let mut session = ctx.session.borrow_mut();
        session.is_opening = false;
        session.forget_interruption();
        session.look_for_subtitles_of_new_stream();
    }
    Ok(())
}

/// Logs the chosen stream's metadata and redacted URL when starting or switching playback.
fn log_chosen_stream(ctx: &BridgeContext, index: usize, plan: StartPlan, message: &str) {
    let (total_links, chosen) = {
        let session = ctx.session.borrow();
        (session.links.len(), session.links.get(index).cloned())
    };
    if let Some(link) = chosen {
        let url = core_model::redact_url(&link.url);
        tracing::debug!(
            index,
            total_links,
            source = %link.source,
            name = %link.name,
            quality = link.quality,
            link_type = %link.link_type,
            %url,
            ?plan,
            "{message}"
        );
    } else {
        tracing::debug!(index, total_links, ?plan, "{message}");
    }
}

/// Starts the stream the opening picked, from where the title was left off (or from the start
/// on a source that can't skip ahead that far, saying so).
pub(crate) fn start_selected(ctx: &BridgeContext, ui: &CloudStream, index: usize) {
    let seek = ctx.session.borrow().seek_of(index);
    let wanted_ms = resume_position(ctx);
    let plan = start_plan(seek, wanted_ms);
    log_chosen_stream(ctx, index, plan, "starting the stream the opening picked");
    match play_stream(ctx, index, plan, false) {
        Ok(()) => {
            let mut session = ctx.session.borrow_mut();
            session.flaws.started(ChosenBy::App, wanted_ms);
            drop(session);
            show_from_start_feedback(ui, plan, PickedBy::Open);
        }
        Err(error) => {
            tracing::warn!(%error, index, "the picked stream did not start");
            ui.set_notice(format!("Cannot start playback: {error}").into());
        }
    }
}

/// Where the target was left off (0 when it was finished or never started).
fn resume_position(ctx: &BridgeContext) -> i64 {
    let (Some(playback), Some(item)) =
        (&ctx.services.playback, ctx.session.borrow().target.clone())
    else {
        return 0;
    };
    playback.resume_position_ms(&item).unwrap_or_else(|error| {
        tracing::warn!(%error, "could not read the saved position; starting from the beginning");
        0
    })
}

/// Applies the Settings demuxer budget for active playback.
fn apply_watching_cache(ctx: &BridgeContext, playback: &app_services::PlaybackService) {
    let cache = ctx.services.settings.video_cache().unwrap_or_default();
    if let Err(error) = playback.set_cache_limits(cache.while_watching()) {
        tracing::warn!(%error, "the video cache size could not be given to the player");
    }
}

/// Plays the source of the list the viewer chose from where they are in the title.
pub(crate) fn switch_source(ctx: &BridgeContext, index: usize) {
    if let Some(ui) = ctx.window() {
        switch_to(ctx, index, place_in_title(ctx, &ui), ChosenBy::Viewer);
    }
}

/// Plays another source of the list at `wanted_ms` (catching up, or from the start past that on a
/// source that can't skip ahead, saying so).
pub(crate) fn switch_to(ctx: &BridgeContext, index: usize, wanted_ms: i64, chosen_by: ChosenBy) {
    let Some(ui) = ctx.window() else {
        return;
    };
    let seek = ctx.session.borrow().seek_of(index);
    let plan = start_plan(seek, wanted_ms);
    log_chosen_stream(ctx, index, plan, "switching the source");
    match play_stream(ctx, index, plan, false) {
        Ok(()) => {
            let mut session = ctx.session.borrow_mut();
            session.selected = index;
            session.flaws.started(chosen_by, wanted_ms);
            drop(session);
            withdraw_offer(&ui);
            reset_tracks_ui(ctx, &ui);
            sync_subtitles_indicator(ctx, &ui);
            show_sources(ctx);
            let label = ctx.session.borrow().links.get(index).map(full_label);
            let told = show_from_start_feedback(&ui, plan, PickedBy::Switch);
            if let (Some(label), false) = (label, told) {
                show_feedback(&ui, "source", source_text(&label), None);
            }
        }
        Err(error) => {
            tracing::warn!(%error, index, "switching the source failed");
            ui.set_notice(format!("Cannot switch source: {error}").into());
        }
    }
}
