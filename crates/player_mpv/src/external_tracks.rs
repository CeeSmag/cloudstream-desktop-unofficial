//! Lazy catalog of a stream's external subtitle and audio tracks.
//!
//! Instead of eagerly running `sub-add` for dozens of downloaded subtitle files or `audio-add` for
//! every unselected separate audio URL (which forces libmpv to parse every subtitle cue and open
//! live HTTP demuxers for unselected audio), this catalog keeps only lightweight metadata in RAM
//! and exposes them in `tracks()` with virtual IDs starting at [`VIRTUAL_TRACK_BASE`].
//!
//! At most one external subtitle and one external audio track are attached to libmpv at any time;
//! switching tracks or turning them off removes the previous external track first.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use player_api::{AudioSource, MediaTrack, SubtitleSource, TrackKind};

use crate::audio_attacher::audio_title;
use crate::mpv_api::MpvHandle;
use crate::mpv_option_format::subtitle_label;
use crate::track_reader::read_tracks;

/// Which stream is current; bumped on every `play` and `stop` so stale background work stops.
pub(crate) type StreamGeneration = Arc<AtomicU64>;

/// Virtual track ID base for catalog entries not yet loaded into libmpv (real mpv IDs start at 1).
pub(crate) const VIRTUAL_TRACK_BASE: i64 = 100_000;

/// Encodes external track slot `index` into a stable menu ID that never collides with mpv IDs.
pub(crate) fn virtual_id(index: usize) -> i64 {
    VIRTUAL_TRACK_BASE + i64::try_from(index).unwrap_or(i64::MAX - VIRTUAL_TRACK_BASE)
}

/// Decodes a virtual menu ID back to its external track index, or `None` for real mpv IDs.
pub(crate) fn virtual_index(id: i64) -> Option<usize> {
    (id >= VIRTUAL_TRACK_BASE)
        .then(|| usize::try_from(id - VIRTUAL_TRACK_BASE).ok())
        .flatten()
}

#[derive(Default)]
struct Catalog {
    generation: u64,
    subtitles: Vec<SubtitleSource>,
    active_subtitle: Option<usize>,
    audio: Vec<AudioSource>,
    active_audio: Option<usize>,
    /// The last separate audio file that was asked for could not be added.
    has_audio_failed: bool,
}

/// Thread-safe lazy external track catalog shared between `MpvPlayer`, `EventWorker`, and
/// `audio_attacher`.
#[derive(Default)]
pub(crate) struct ExternalTracks {
    catalog: Mutex<Catalog>,
    dirty: AtomicBool,
    subtitle_switch: Mutex<()>,
    audio_switch: Mutex<()>,
}

impl ExternalTracks {
    fn lock(&self) -> std::sync::MutexGuard<'_, Catalog> {
        self.catalog.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Starts a new stream: bumps `stream_generation` and installs its external track metadata
    /// under one lock so late work from the previous stream can never see or overwrite it.
    pub(crate) fn reset_for_stream(
        &self,
        stream_generation: &AtomicU64,
        subtitles: Vec<SubtitleSource>,
        audio: Vec<AudioSource>,
    ) -> u64 {
        let mut cat = self.lock();
        let next = stream_generation.fetch_add(1, Ordering::SeqCst) + 1;
        cat.generation = next;
        cat.subtitles = subtitles;
        cat.active_subtitle = None;
        cat.audio = audio;
        cat.active_audio = None;
        cat.has_audio_failed = false;
        self.dirty.store(true, Ordering::Release);
        next
    }

    /// Stops playback: bumps `stream_generation` and releases catalog storage immediately.
    pub(crate) fn clear_for_stop(&self, stream_generation: &AtomicU64) -> u64 {
        let mut cat = self.lock();
        let next = stream_generation.fetch_add(1, Ordering::SeqCst) + 1;
        cat.generation = next;
        cat.subtitles.clear();
        cat.subtitles.shrink_to_fit();
        cat.active_subtitle = None;
        cat.audio.clear();
        cat.audio.shrink_to_fit();
        cat.active_audio = None;
        cat.has_audio_failed = false;
        self.dirty.store(true, Ordering::Release);
        next
    }

    /// Records newly delivered external subtitles for the current stream without calling `sub-add`.
    pub(crate) fn add_subtitles(&self, subtitles: &[SubtitleSource]) {
        if subtitles.is_empty() {
            return;
        }
        let mut cat = self.lock();
        let mut added = false;
        for sub in subtitles {
            if !cat.subtitles.iter().any(|known| known.url == sub.url) {
                cat.subtitles.push(sub.clone());
                added = true;
            }
        }
        if added {
            self.dirty.store(true, Ordering::Release);
        }
    }

    /// Marks the track list as needing a refresh by `EventWorker`.
    pub(crate) fn mark_dirty(&self) {
        self.dirty.store(true, Ordering::Release);
    }

    /// True once when external track metadata or active selection changed since the last check.
    pub(crate) fn take_dirty(&self) -> bool {
        self.dirty.swap(false, Ordering::AcqRel)
    }

    /// Number of external subtitles registered for `generation` (for diagnostics).
    pub(crate) fn subtitle_count(&self, generation: u64) -> usize {
        let cat = self.lock();
        if cat.generation == generation {
            cat.subtitles.len()
        } else {
            0
        }
    }

    /// Number of external audio files registered for `generation` (for diagnostics).
    pub(crate) fn audio_count(&self, generation: u64) -> usize {
        let cat = self.lock();
        if cat.generation == generation {
            cat.audio.len()
        } else {
            0
        }
    }

    /// Builds the full track list exposed to the UI: embedded mpv tracks + lazy external tracks.
    pub(crate) fn merged_tracks(
        &self,
        generation: u64,
        mpv_tracks: &[MediaTrack],
    ) -> Vec<MediaTrack> {
        let mut merged: Vec<MediaTrack> = mpv_tracks
            .iter()
            .filter(|track| !track.external)
            .cloned()
            .collect();
        let ext_audio_selected = has_selected_external(mpv_tracks, TrackKind::Audio);
        let ext_sub_selected = has_selected_external(mpv_tracks, TrackKind::Subtitle);
        let cat = self.lock();
        if cat.generation != generation {
            return merged;
        }
        append_external_audio(&mut merged, &cat, ext_audio_selected);
        append_external_subtitles(&mut merged, &cat, ext_sub_selected);
        merged
    }

    /// Looks up external subtitle `index` for `generation`.
    pub(crate) fn subtitle_at(&self, generation: u64, index: usize) -> Option<SubtitleSource> {
        let cat = self.lock();
        (cat.generation == generation)
            .then(|| cat.subtitles.get(index).cloned())
            .flatten()
    }

    /// Looks up external audio `index` for `generation`.
    pub(crate) fn audio_at(&self, generation: u64, index: usize) -> Option<AudioSource> {
        let cat = self.lock();
        (cat.generation == generation)
            .then(|| cat.audio.get(index).cloned())
            .flatten()
    }

    /// The menu ID of the external subtitle at `url` in `generation`.
    pub(crate) fn subtitle_id(&self, generation: u64, url: &str) -> Option<i64> {
        let cat = self.lock();
        if cat.generation != generation {
            return None;
        }
        let index = cat.subtitles.iter().position(|known| known.url == url)?;
        Some(virtual_id(index))
    }

    /// Records the active external subtitle index for `generation`; returns false if stale.
    pub(crate) fn set_active_subtitle(&self, generation: u64, index: Option<usize>) -> bool {
        let mut cat = self.lock();
        if cat.generation != generation {
            return false;
        }
        cat.active_subtitle = index;
        self.dirty.store(true, Ordering::Release);
        true
    }

    /// Records the active external audio index for `generation`; returns false if stale.
    pub(crate) fn set_active_audio(&self, generation: u64, index: Option<usize>) -> bool {
        let mut cat = self.lock();
        if cat.generation != generation {
            return false;
        }
        cat.active_audio = index;
        if index.is_some() {
            // Another file is on its way.
            cat.has_audio_failed = false;
        }
        self.dirty.store(true, Ordering::Release);
        true
    }

    /// Records that external audio `index` could not be added, if it is still the wanted one.
    pub(crate) fn note_audio_failed(&self, generation: u64, index: usize) {
        let mut cat = self.lock();
        if cat.generation == generation && cat.active_audio == Some(index) {
            cat.has_audio_failed = true;
        }
    }

    /// Whether a separate audio file gives stream `generation` its sound, or still may.
    pub(crate) fn may_bring_sound(&self, generation: u64) -> bool {
        let cat = self.lock();
        cat.generation != generation || (!cat.audio.is_empty() && !cat.has_audio_failed)
    }

    /// True if `generation` is still current and `index` is still the requested external audio.
    pub(crate) fn is_active_audio(&self, generation: u64, index: usize) -> bool {
        let cat = self.lock();
        cat.generation == generation && cat.active_audio == Some(index)
    }

    /// Serializes `sub-remove` + `sub-add` so at most one external subtitle is ever in libmpv.
    pub(crate) fn lock_subtitle_switch(&self) -> std::sync::MutexGuard<'_, ()> {
        self.subtitle_switch
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// Serializes `audio-remove` + `audio-add` so at most one external audio is ever in libmpv.
    pub(crate) fn lock_audio_switch(&self) -> std::sync::MutexGuard<'_, ()> {
        self.audio_switch
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }
}

fn has_selected_external(tracks: &[MediaTrack], kind: TrackKind) -> bool {
    tracks
        .iter()
        .any(|track| track.external && track.kind == kind && track.selected)
}

fn append_external_audio(out: &mut Vec<MediaTrack>, cat: &Catalog, mpv_selected: bool) {
    for (index, _) in cat.audio.iter().enumerate() {
        out.push(MediaTrack {
            id: virtual_id(index),
            kind: TrackKind::Audio,
            language: String::new(),
            title: audio_title(index),
            selected: cat.active_audio == Some(index) && mpv_selected,
            external: true,
        });
    }
}

fn append_external_subtitles(out: &mut Vec<MediaTrack>, cat: &Catalog, mpv_selected: bool) {
    for (index, sub) in cat.subtitles.iter().enumerate() {
        out.push(MediaTrack {
            id: virtual_id(index),
            kind: TrackKind::Subtitle,
            language: String::new(),
            title: subtitle_label(sub).to_owned(),
            selected: cat.active_subtitle == Some(index) && mpv_selected,
            external: true,
        });
    }
}

/// Removes every currently attached external track of `kind` from libmpv, freeing its demuxer and
/// parsed buffers immediately.
pub(crate) fn remove_external_tracks(handle: &MpvHandle, kind: TrackKind) {
    let command = match kind {
        TrackKind::Audio => "audio-remove",
        TrackKind::Subtitle => "sub-remove",
    };
    let tracks = read_tracks(|name| handle.get_string(name));
    for track in tracks
        .into_iter()
        .filter(|track| track.external && track.kind == kind)
    {
        let id = track.id.to_string();
        if let Err(error) = handle.command(&[command, &id]) {
            tracing::debug!(%error, command, id = track.id, "could not remove old external track");
        }
    }
}

#[cfg(test)]
#[path = "external_tracks_tests.rs"]
mod tests;
