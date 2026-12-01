//! Adds a video-only stream's separate audio files once the stream has loaded.
//!
//! Opening a remote file can take seconds, so it never runs on the event thread. The files are
//! added one after another in the provider's order: the first is selected (the stream has no
//! audio of its own), the others are offered in the audio menu. A switch to another stream stops
//! the work before the next file.

use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::Instant;

use core_model::redact_url;
use player_api::AudioSource;

use crate::mpv_api::MpvHandle;
use crate::subtitle_attacher::StreamGeneration;

/// How `audio-add` adds file number `index`: the first plays at once, the rest wait in the menu.
pub(crate) fn audio_add_flag(index: usize) -> &'static str {
    if index == 0 {
        "select"
    } else {
        "auto"
    }
}

/// The audio menu's name for file number `index` (the library's `AudioFile` has no label).
pub(crate) fn audio_title(index: usize) -> String {
    format!("Audio {}", index + 1)
}

/// Adds `files` to stream `generation` on a background thread; stops when another stream starts.
pub(crate) fn add_audio_in_background(
    handle: Arc<MpvHandle>,
    current: StreamGeneration,
    generation: u64,
    files: Vec<AudioSource>,
) {
    tracing::info!(
        generation,
        files = files.len(),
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
                add_one(&handle, index, file);
            }
        });
    if let Err(error) = spawned {
        tracing::warn!(%error, generation, "could not start adding the separate audio files");
    }
}

fn add_one(handle: &MpvHandle, index: usize, file: &AudioSource) {
    let started = Instant::now();
    let title = audio_title(index);
    let outcome = handle.command(&["audio-add", &file.url, audio_add_flag(index), &title]);
    let elapsed_ms = started.elapsed().as_millis();
    let address = redact_url(&file.url);
    match outcome {
        Ok(()) => tracing::info!(%address, index, elapsed_ms, "audio file added"),
        Err(error) => {
            tracing::warn!(%address, index, elapsed_ms, %error, "audio file could not be added")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn audio_add_flag_selects_only_the_first_file() {
        assert_eq!(audio_add_flag(0), "select");
        assert_eq!(audio_add_flag(1), "auto");
        assert_eq!(audio_add_flag(7), "auto");
    }

    #[test]
    fn audio_title_numbers_from_one() {
        assert_eq!(audio_title(0), "Audio 1");
        assert_eq!(audio_title(2), "Audio 3");
    }
}
