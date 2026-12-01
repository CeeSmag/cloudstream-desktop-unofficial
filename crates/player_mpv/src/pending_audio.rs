//! A video-only stream's separate audio files, waiting for the stream to finish loading.
//!
//! `play` moves the stream generation on (under the subtitle queue's lock) and then queues the
//! audio files for that generation here. The event thread only hands files to the stream that is
//! both loaded and current, and `LoadTracker` credits a `FileLoaded` to the stream whose
//! `StartFile` came before it, so a late event of a replaced stream can never take the new
//! stream's files, and the new stream cannot load before its files are queued (it is opened
//! after).

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, PoisonError};

use player_api::AudioSource;

use crate::pending_files::PendingFiles;

/// Audio files waiting for their stream (see [`PendingFiles`]).
pub(crate) type PendingAudio = PendingFiles<AudioSource>;

/// Queues `files` for stream `generation`, dropping whatever waited for an earlier stream.
pub(crate) fn queue_audio(pending: &Mutex<PendingAudio>, generation: u64, files: Vec<AudioSource>) {
    pending
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .replace(generation, files);
}

/// The audio files to add now: those waiting for stream `loaded`, provided it is still current.
pub(crate) fn take_audio_when_loaded(
    pending: &Mutex<PendingAudio>,
    generation: &AtomicU64,
    loaded: Option<u64>,
) -> Option<(u64, Vec<AudioSource>)> {
    let stream = loaded.filter(|stream| *stream == generation.load(Ordering::SeqCst))?;
    let files = pending
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .take_for(stream);
    (!files.is_empty()).then_some((stream, files))
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::time::Duration;

    use super::*;

    fn file(name: &str) -> AudioSource {
        AudioSource {
            url: format!("https://a.test/{name}.m4a"),
            headers: Vec::new(),
        }
    }

    #[test]
    fn audio_is_handed_once_to_the_loaded_current_stream() {
        let pending = Mutex::new(PendingAudio::default());
        let generation = AtomicU64::new(4);
        queue_audio(&pending, 4, vec![file("en"), file("ja")]);
        let (stream, files) =
            take_audio_when_loaded(&pending, &generation, Some(4)).expect("handed over");
        assert_eq!((stream, files.len()), (4, 2));
        assert!(take_audio_when_loaded(&pending, &generation, Some(4)).is_none());
    }

    #[test]
    fn a_late_loaded_event_of_the_replaced_stream_takes_nothing() {
        // Stream 4 queued its audio; the viewer switched (generation 5) before the event thread
        // read stream 4's FileLoaded. Nothing may be added to stream 5 from it.
        let pending = Mutex::new(PendingAudio::default());
        let generation = AtomicU64::new(4);
        queue_audio(&pending, 4, vec![file("old")]);
        generation.store(5, Ordering::SeqCst);
        queue_audio(&pending, 5, vec![file("new")]);
        assert!(take_audio_when_loaded(&pending, &generation, Some(4)).is_none());
        let (_, files) = take_audio_when_loaded(&pending, &generation, Some(5)).expect("new");
        assert_eq!(files, [file("new")]);
    }

    #[test]
    fn nothing_loaded_or_nothing_queued_hands_over_nothing() {
        let pending = Mutex::new(PendingAudio::default());
        let generation = AtomicU64::new(1);
        assert!(take_audio_when_loaded(&pending, &generation, None).is_none());
        queue_audio(&pending, 1, Vec::new());
        assert!(take_audio_when_loaded(&pending, &generation, Some(1)).is_none());
    }

    const SWITCHES: u64 = 3_000;

    #[test]
    fn switching_while_the_event_thread_takes_never_hands_a_file_to_another_stream() {
        let pending = Arc::new(Mutex::new(PendingAudio::default()));
        let generation = Arc::new(AtomicU64::new(0));
        let player = {
            let (pending, generation) = (Arc::clone(&pending), Arc::clone(&generation));
            std::thread::spawn(move || {
                for stream in 1..=SWITCHES {
                    generation.store(stream, Ordering::SeqCst);
                    queue_audio(&pending, stream, vec![file(&stream.to_string())]);
                }
            })
        };
        let events = {
            let (pending, generation) = (Arc::clone(&pending), Arc::clone(&generation));
            std::thread::spawn(move || {
                let mut handed = Vec::new();
                for _ in 0..SWITCHES * 2 {
                    let loaded = Some(generation.load(Ordering::SeqCst));
                    if let Some(taken) = take_audio_when_loaded(&pending, &generation, loaded) {
                        handed.push(taken);
                    }
                }
                handed
            })
        };
        player.join().expect("player finished");
        let handed = join_within(events, Duration::from_secs(10));
        for (stream, files) in handed {
            assert_eq!(files, [file(&stream.to_string())], "wrong stream's audio");
        }
    }

    fn join_within<T: Send + 'static>(handle: std::thread::JoinHandle<T>, limit: Duration) -> T {
        let (done, finished) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = done.send(handle.join());
        });
        finished
            .recv_timeout(limit)
            .expect("the event thread finished in time")
            .expect("the event thread did not panic")
    }
}
