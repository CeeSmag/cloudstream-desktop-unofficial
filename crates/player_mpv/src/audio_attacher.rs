//! Adds a video-only stream's separate audio files once the stream has loaded.
//!
//! Opening a remote file can take seconds, so it never runs on the event thread. The files are
//! added one after another in the provider's order. When the stream has no audio of its own the
//! first file is selected so the video is not silent; otherwise the stream's own audio keeps
//! playing and every file waits in the audio menu (the official player merges them and lets its
//! own track choice decide, which keeps the stream's track). A switch to another stream stops the
//! work before the next file.

use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::Instant;

use core_model::redact_url;
use player_api::{AudioSource, MediaTrack, TrackKind};

use crate::mpv_api::MpvHandle;
use crate::subtitle_attacher::StreamGeneration;

/// How `audio-add` adds file number `index`: the first plays at once only when the stream has no
/// audio of its own; every other file waits in the menu.
pub(crate) fn audio_add_flag(index: usize, stream_has_audio: bool) -> &'static str {
    if index == 0 && !stream_has_audio {
        "select"
    } else {
        "auto"
    }
}

/// The separate audio files of one loaded stream.
pub(crate) struct AudioBatch {
    /// The stream generation the files belong to.
    pub(crate) generation: u64,
    pub(crate) files: Vec<AudioSource>,
    /// Whether the stream itself carries an audio track (read when it loaded).
    pub(crate) stream_has_audio: bool,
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

/// Adds the batch's files on a background thread; stops when another stream starts.
pub(crate) fn add_audio_in_background(
    handle: Arc<MpvHandle>,
    current: StreamGeneration,
    batch: AudioBatch,
) {
    let AudioBatch {
        generation,
        files,
        stream_has_audio,
    } = batch;
    tracing::info!(
        generation,
        files = files.len(),
        stream_has_audio,
        "adding separate audio files"
    );
    let spawned = std::thread::Builder::new()
        .name("mpv-audio-add".to_owned())
        .spawn(move || {
            for (index, file) in files.iter().enumerate() {
                if current.load(Ordering::SeqCst) != generation {
                    tracing::debug!(generation, "stream replaced; remaining audio files skipped");
                    break;
                }
                add_one(
                    &handle,
                    index,
                    file,
                    audio_add_flag(index, stream_has_audio),
                );
            }
        });
    if let Err(error) = spawned {
        tracing::warn!(%error, generation, "could not start adding the separate audio files");
    }
}

fn add_one(handle: &MpvHandle, index: usize, file: &AudioSource, flag: &str) {
    let started = Instant::now();
    let title = audio_title(index);
    let outcome = handle.command(&["audio-add", &file.url, flag, &title]);
    let elapsed_ms = started.elapsed().as_millis();
    let address = redact_url(&file.url);
    match outcome {
        Ok(()) => tracing::info!(%address, index, flag, elapsed_ms, "audio file added"),
        Err(error) => {
            tracing::warn!(%address, index, elapsed_ms, %error, "audio file could not be added")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn audio_add_flag_selects_the_first_file_of_a_silent_stream() {
        assert_eq!(audio_add_flag(0, false), "select");
        assert_eq!(audio_add_flag(1, false), "auto");
        assert_eq!(audio_add_flag(7, false), "auto");
    }

    #[test]
    fn audio_add_flag_keeps_the_streams_own_audio() {
        assert_eq!(audio_add_flag(0, true), "auto");
        assert_eq!(audio_add_flag(3, true), "auto");
    }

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
    fn has_audio_track_looks_only_at_audio() {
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
