//! Attaches a single selected external audio file in the background.
//!
//! Opening a remote file can take seconds, so it never runs on the UI or event thread. At most one
//! external audio file is attached at a time: any previously attached external audio is removed
//! first (`audio-remove`) so unselected tracks never hold live HTTP demuxers or cache buffers.

use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::Instant;

use core_model::redact_url;
use player_api::{AudioSource, MediaTrack, TrackKind};

use crate::external_tracks::{remove_external_tracks, ExternalTracks, StreamGeneration};
use crate::mpv_api::MpvHandle;

/// Parameters for attaching a single external audio track on a background thread.
pub(crate) struct ExternalAudioRequest {
    pub(crate) handle: Arc<MpvHandle>,
    pub(crate) current: StreamGeneration,
    pub(crate) external_tracks: Arc<ExternalTracks>,
    pub(crate) generation: u64,
    pub(crate) index: usize,
    pub(crate) file: AudioSource,
}

/// Whether the loaded stream carries an audio track of its own.
pub(crate) fn has_audio_track(tracks: &[MediaTrack]) -> bool {
    tracks
        .iter()
        .any(|track| track.kind == TrackKind::Audio && !track.external)
}

/// The audio menu's name for file number `index` (the library's `AudioFile` has no label).
pub(crate) fn audio_title(index: usize) -> String {
    format!("Audio {}", index + 1)
}

/// Replaces any attached external audio with `request.file` on a background thread.
/// Aborts before touching mpv if another stream or audio selection superseded it.
pub(crate) fn attach_external_audio_in_background(request: ExternalAudioRequest) {
    let generation = request.generation;
    let index = request.index;
    let spawned = std::thread::Builder::new()
        .name("mpv-audio-add".to_owned())
        .spawn(move || run_attach(request));
    if let Err(error) = spawned {
        tracing::warn!(%error, generation, index, "could not start attaching external audio");
    }
}

fn run_attach(request: ExternalAudioRequest) {
    let _guard = request.external_tracks.lock_audio_switch();
    if !is_still_wanted(&request) {
        tracing::debug!(
            generation = request.generation,
            index = request.index,
            "external audio attach superseded before starting"
        );
        return;
    }
    remove_external_tracks(&request.handle, TrackKind::Audio);
    if !add_one(&request.handle, request.index, &request.file) {
        request
            .external_tracks
            .note_audio_failed(request.generation, request.index);
    }
    request.external_tracks.mark_dirty();
}

fn is_still_wanted(request: &ExternalAudioRequest) -> bool {
    request.current.load(Ordering::SeqCst) == request.generation
        && request
            .external_tracks
            .is_active_audio(request.generation, request.index)
}

/// Adds the file and selects it; returns whether mpv took it.
fn add_one(handle: &MpvHandle, index: usize, file: &AudioSource) -> bool {
    let started = Instant::now();
    let title = audio_title(index);
    let outcome = handle.command(&["audio-add", &file.url, "select", &title]);
    let elapsed_ms = started.elapsed().as_millis();
    let address = redact_url(&file.url);
    let is_added = outcome.is_ok();
    match outcome {
        Ok(()) => tracing::info!(%address, index, elapsed_ms, "external audio file attached"),
        Err(error) => {
            tracing::warn!(%address, index, elapsed_ms, %error, "external audio file could not be added")
        }
    }
    is_added
}

#[cfg(test)]
mod tests {
    use super::*;

    fn track(kind: TrackKind) -> MediaTrack {
        MediaTrack {
            id: 1,
            kind,
            language: String::new(),
            title: String::new(),
            selected: false,
            external: false,
        }
    }

    #[test]
    fn has_audio_track_looks_only_at_embedded_audio() {
        assert!(!has_audio_track(&[]));
        assert!(!has_audio_track(&[track(TrackKind::Subtitle)]));
        assert!(has_audio_track(&[
            track(TrackKind::Subtitle),
            track(TrackKind::Audio)
        ]));
        let added = MediaTrack {
            external: true,
            ..track(TrackKind::Audio)
        };
        assert!(
            !has_audio_track(&[added]),
            "an added file is not the stream's own"
        );
    }

    #[test]
    fn audio_title_numbers_from_one() {
        assert_eq!(audio_title(0), "Audio 1");
        assert_eq!(audio_title(2), "Audio 3");
    }
}
