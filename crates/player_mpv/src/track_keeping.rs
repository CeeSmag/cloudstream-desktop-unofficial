//! The event thread's part in keeping the viewer's tracks over a lost connection: takes them when
//! a stream ends, and puts them back when the same stream has loaded once more.

use player_api::TrackKind;

use crate::event_worker::EventWorker;
use crate::external_tracks::{remove_external_tracks, virtual_index};
use crate::kept_tracks::{selected_id, Chosen, KeptSubtitle};
use crate::mpv_option_format::subtitle_label;

impl EventWorker {
    /// Remembers the tracks of the stream that just ended; nothing for one that never loaded.
    pub(crate) fn keep_tracks(&self, loaded: Option<u64>) {
        let Some(generation) = loaded else {
            return;
        };
        let tracks = self.tracker.tracks();
        let shown = selected_id(&tracks, TrackKind::Subtitle);
        let subtitle = match (shown, shown.and_then(virtual_index)) {
            (_, Some(index)) => {
                let file = self.external_tracks.subtitle_at(generation, index);
                file.map(KeptSubtitle::File)
            }
            (Some(id), None) => Some(KeptSubtitle::Own(id)),
            (None, None) => {
                let is_off = self.subtitle_preference.is_changed_by_viewer(generation);
                is_off.then_some(KeptSubtitle::Off)
            }
        };
        let audio = selected_id(&tracks, TrackKind::Audio);
        self.kept_tracks
            .keep(generation, Chosen { audio, subtitle });
    }

    /// Plays and shows what was chosen before stream `generation` broke off. Returns false when
    /// nothing is known of its sound: the ordinary choice is made then.
    pub(crate) fn put_tracks_back(&self, generation: u64) -> bool {
        let mut has_audio = false;
        self.kept_tracks.put_back(generation, |chosen| {
            if let Some(id) = chosen.audio {
                has_audio = self.put_audio_back(generation, id);
            }
            if let Some(subtitle) = &chosen.subtitle {
                self.put_subtitle_back(generation, subtitle);
            }
        });
        if has_audio {
            self.refresh_tracks(Some(generation));
        }
        has_audio
    }

    fn put_audio_back(&self, generation: u64, id: i64) -> bool {
        if let Some(index) = virtual_index(id) {
            let file = self.external_tracks.audio_at(generation, index);
            let is_there = file.is_some();
            if let Some(file) = file {
                self.attach_audio(generation, index, file);
            }
            return is_there;
        }
        let tracks = self.tracker.tracks();
        let is_there = tracks
            .iter()
            .any(|track| track.kind == TrackKind::Audio && track.id == id);
        is_there && self.set("aid", &id.to_string())
    }

    fn put_subtitle_back(&self, generation: u64, subtitle: &KeptSubtitle) {
        let _guard = self.external_tracks.lock_subtitle_switch();
        remove_external_tracks(&self.handle, TrackKind::Subtitle);
        let active = match subtitle {
            KeptSubtitle::Off => {
                self.set("sid", "no");
                None
            }
            KeptSubtitle::Own(id) => {
                self.set("sid", &id.to_string());
                None
            }
            KeptSubtitle::File(file) => {
                self.external_tracks
                    .add_subtitles(std::slice::from_ref(file));
                let id = self.external_tracks.subtitle_id(generation, &file.url);
                let command = ["sub-add", &file.url, "select", subtitle_label(file)];
                match self.handle.command(&command) {
                    Ok(()) => id.and_then(virtual_index),
                    Err(error) => {
                        tracing::warn!(%error, "could not show the subtitle again");
                        None
                    }
                }
            }
        };
        let _ = self.external_tracks.set_active_subtitle(generation, active);
    }

    fn set(&self, property: &str, value: &str) -> bool {
        let outcome = self.handle.set_property(property, value);
        if let Err(error) = &outcome {
            tracing::warn!(%error, property, "could not go back to the track chosen before");
        }
        outcome.is_ok()
    }
}
