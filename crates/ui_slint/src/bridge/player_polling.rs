//! Keeps the player screen in step with the player: status a few times a second, frames at the
//! display rate.
//!
//! Frames used to be copied only on the 200 ms UI tick, so video played at 5 frames per second.
//! They now have their own 16 ms timer and are copied only when a new one exists.

use player_api::{MediaTrack, PlaybackState, PlaybackStatus, TrackKind};
use slint::{ComponentHandle, Image, ModelRc, SharedPixelBuffer, VecModel};

use crate::check_text::subtitles_loading_text;
use crate::feedback_text::{audio_only, waiting_text};
use crate::online_subtitle_text::FINDING_ONLINE_TEXT;
use crate::seek_bar::format_time;
use crate::track_menu::{track_rows, TrackRow};
use crate::{CloudStream, StreamInterruption, TrackChoice};

use super::bridge_context::BridgeContext;
use super::direct_video::{hide_direct_video, show_direct_video};
use super::keep_awake_sync::sync_keep_awake;
use super::online_subtitle_panel::show_online_list;
use super::online_subtitle_search::find_missing_subtitles;
use super::playback_reactions::react_to_status;
use super::player_callbacks::flush_single_click;
use super::player_feedback::show_notices;
use super::player_seeking::{send_due_seek, shown_position};
use super::player_timeline::show_timeline;
use super::source_flaws::watch_flaws;
use super::stream_recovery::{follow_interruption, show_interruption};
use super::subtitle_timing::sync_subtitle_timing;

/// Updates position, times, pause, buffering, tracks and the video surface size.
pub(crate) fn poll_player(ctx: &BridgeContext, ui: &CloudStream) {
    let Some(playback) = &ctx.services.playback else {
        return;
    };
    if !ui.get_player_open() {
        return;
    }
    let told = playback.tick();
    let status = show_interruption(ctx, ui, &told);
    show_status(ctx, ui, &status);
    let tracks = playback.tracks();
    show_tracks_if_changed(ctx, ui, &tracks);
    find_missing_subtitles(ctx, &status, &tracks);
    show_online_list(ctx, ui);
    sync_subtitles_indicator(ctx, ui);
    sync_subtitle_timing(ctx, ui);
    let notices = playback.take_notices();
    show_notices(ctx, ui, &notices);
    show_timeline(ctx, ui, &status);
    follow_window_size(ctx, ui);
    sync_keep_awake(ctx, ui.get_player_open(), &status.state);
    if ctx.session.borrow().is_opening || watch_flaws(ctx, ui, &status, &notices) {
        return;
    }
    if !follow_interruption(ctx, ui, &told) {
        react_to_status(ctx, ui, &told.state);
    }
}

/// Position, times, pause and what the picture waits for.
fn show_status(ctx: &BridgeContext, ui: &CloudStream, status: &PlaybackStatus) {
    let position_ms = shown_position(ctx, status.position_ms);
    ui.set_position_ms(position_ms as f32);
    ui.set_duration_ms(status.duration_ms.max(1) as f32);
    ui.set_position_text(format_time(position_ms).into());
    ui.set_duration_text(format_time(status.duration_ms).into());
    let session = ctx.session.borrow();
    let is_live = session
        .target
        .as_ref()
        .is_some_and(|item| item.kind.is_live());
    ui.set_player_live(is_live);
    ui.set_paused(status.state == PlaybackState::Paused);
    // The card says it when the connection was lost.
    let is_away = ui.global::<StreamInterruption>().get_shown();
    let waiting = if is_away {
        String::new()
    } else {
        waiting_text(status)
    };
    ui.set_player_waiting(waiting.into());
    ui.set_player_audio_only(audio_only(status));
    ui.set_fullscreen(ui.window().is_fullscreen());
}

/// Clears cached track menus immediately when switching sources so stale tracks never linger.
pub(crate) fn reset_tracks_ui(ctx: &BridgeContext, ui: &CloudStream) {
    ctx.session.borrow_mut().shown_tracks.clear();
    ui.set_audio_tracks(track_model(&[]));
    ui.set_subtitle_tracks(track_model(&track_rows(&[], TrackKind::Subtitle, &[])));
}

/// Updates the player's Subtitles loading indicator from search, downloads, and mpv attachment.
pub(crate) fn sync_subtitles_indicator(ctx: &BridgeContext, ui: &CloudStream) {
    let (searching, downloads, is_finding_online) = {
        let session = ctx.session.borrow();
        let snapshot = session
            .subtitle_delivery
            .as_ref()
            .map(super::subtitle_delivery::SubtitleDeliveryHandle::snapshot)
            .unwrap_or_default();
        // Without a delivery (no preferred language) nothing is searched for or downloaded.
        let searching = session.sources_searching && session.subtitle_delivery.is_some();
        (searching, snapshot, session.online.is_finding_missing())
    };
    let mpv_pending = ctx
        .services
        .playback
        .as_ref()
        .map_or(0, |playback| playback.pending_subtitles());
    match subtitles_loading_text(searching, downloads, mpv_pending) {
        Some(text) => {
            ui.set_subtitles_loading(true);
            ui.set_subtitles_status(text.into());
        }
        None => {
            // The provider is done, which is what the focus was for.
            if ctx.session.borrow_mut().on_subtitles_finished_focus() {
                ui.set_focus_subtitles(false);
            }
            let status = if is_finding_online {
                FINDING_ONLINE_TEXT
            } else {
                ""
            };
            ui.set_subtitles_loading(is_finding_online);
            ui.set_subtitles_status(status.into());
        }
    }
}

/// Shows the newest video frame, if there is one the screen has not shown yet.
pub(crate) fn show_latest_frame(ctx: &BridgeContext, ui: &CloudStream) {
    let Some(playback) = &ctx.services.playback else {
        return;
    };
    if !ui.get_player_open() {
        return;
    }
    ctx.session
        .borrow_mut()
        .interface_pauses
        .note_round(std::time::Instant::now());
    send_due_seek(ctx);
    flush_single_click(ctx);
    if let Some(target) = playback.direct_target() {
        show_direct_video(ctx, ui, &*target);
        return;
    }
    // The player may have left its own surface for one of the ways below.
    hide_direct_video(ctx, ui);
    if let Some(target) = playback.gl_target() {
        // Zero-copy: the window's own redraw draws the picture. Ask for one while the player
        // waits to be attached to the GL context and whenever it has a new picture.
        if !ctx.gl.is_attached() || target.frame_pending() {
            ui.window().request_redraw();
        }
        return;
    }
    let last = ctx.session.borrow().last_frame;
    if let Some(frame) = playback.latest_frame(last) {
        ctx.session.borrow_mut().last_frame = frame.serial;
        let buffer = SharedPixelBuffer::<slint::Rgba8Pixel>::clone_from_slice(
            &frame.rgba,
            frame.width,
            frame.height,
        );
        ui.set_video_frame(Image::from_rgba8(buffer));
    }
}

/// Drops the painted picture so leave/close/a new open do not keep the last stream on screen.
pub(crate) fn clear_video_frame(ctx: &BridgeContext, ui: &CloudStream) {
    ctx.session.borrow_mut().last_frame = 0;
    ctx.gl.forget_picture();
    ui.set_video_frame(Image::default());
}

/// Rebuilding the track menus every tick reset them while open; now only when the tracks change.
fn show_tracks_if_changed(ctx: &BridgeContext, ui: &CloudStream, tracks: &[MediaTrack]) {
    if ctx.session.borrow().shown_tracks == tracks {
        return;
    }
    let preferred = ctx
        .services
        .settings
        .preferred_subtitles()
        .unwrap_or_else(|error| {
            tracing::warn!(%error, "cannot read the preferred subtitle languages");
            Vec::new()
        });
    ui.set_audio_tracks(track_model(&track_rows(tracks, TrackKind::Audio, &[])));
    ui.set_subtitle_tracks(track_model(&track_rows(
        tracks,
        TrackKind::Subtitle,
        &preferred,
    )));
    ctx.session.borrow_mut().shown_tracks = tracks.to_vec();
}

fn track_model(rows: &[TrackRow]) -> ModelRc<TrackChoice> {
    ModelRc::new(VecModel::from(
        rows.iter()
            .map(|row| TrackChoice {
                label: row.label.clone().into(),
                id: i32::try_from(row.id).unwrap_or(-1),
                flag: row.flag.clone().into(),
                selected: row.selected,
            })
            .collect::<Vec<_>>(),
    ))
}

/// The player renders at the window's size (it was never told, so it rendered at its default).
pub(crate) fn follow_window_size(ctx: &BridgeContext, ui: &CloudStream) {
    let Some(playback) = &ctx.services.playback else {
        return;
    };
    let size = ui.window().size();
    let wanted = (size.width, size.height);
    if ctx.session.borrow().surface_size != wanted && wanted.0 > 0 && wanted.1 > 0 {
        playback.set_surface_size(wanted.0, wanted.1);
        ctx.session.borrow_mut().surface_size = wanted;
    }
}
