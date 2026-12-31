//! What the viewer hears and reads in a stream that broke off, for the moment it is opened once
//! more: the same audio track and the same subtitle, or none if they had turned it off.
//!
//! Taken when a stream ends (event thread), handed on to the next one when that is the same stream
//! once more (`play`), and put back when it has loaded (event thread). A choice made in between
//! (UI thread) replaces what was kept, also in the middle of the putting back.

use std::sync::{Mutex, MutexGuard, PoisonError};

use player_api::{MediaTrack, SubtitleSource, TrackKind};

/// The subtitle of a stream.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum KeptSubtitle {
    /// The viewer turned subtitles off.
    Off,
    /// A track of the stream itself.
    Own(i64),
    /// An external file.
    File(SubtitleSource),
}

/// The tracks chosen in a stream; `None` where nothing is known, so the preferences decide.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) struct Chosen {
    /// The id of the audio track; those of separate files are the same in every stream of a link.
    pub(crate) audio: Option<i64>,
    pub(crate) subtitle: Option<KeptSubtitle>,
}

/// The track of `kind` that plays or shows.
pub(crate) fn selected_id(tracks: &[MediaTrack], kind: TrackKind) -> Option<i64> {
    let mut of_kind = tracks.iter().filter(|track| track.kind == kind);
    of_kind.find(|track| track.selected).map(|track| track.id)
}

/// The choice kept, with the generation of the stream it belongs to.
#[derive(Default)]
pub(crate) struct KeptTracks {
    kept: Mutex<Option<(u64, Chosen)>>,
}

impl KeptTracks {
    fn lock(&self) -> MutexGuard<'_, Option<(u64, Chosen)>> {
        self.kept.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Stream `generation` ended with these tracks. An older stream that is only now heard of
    /// does not replace what a newer one left.
    pub(crate) fn keep(&self, generation: u64, chosen: Chosen) {
        let mut kept = self.lock();
        if kept.as_ref().is_none_or(|(of, _)| *of <= generation) {
            *kept = Some((generation, chosen));
        }
    }

    /// Stream `from` is opened once more as stream `to`. When `from` never loaded, this is still
    /// what the last one that did had left.
    pub(crate) fn hand_on(&self, from: u64, to: u64) {
        if let Some((generation, _)) = self.lock().as_mut() {
            if *generation == from {
                *generation = to;
            }
        }
    }

    /// What stream `generation` is to play and show.
    pub(crate) fn of(&self, generation: u64) -> Option<Chosen> {
        let kept = self.lock();
        let (of, chosen) = kept.as_ref()?;
        (*of == generation).then(|| chosen.clone())
    }

    /// Has `apply` play and show what was kept for stream `generation`, and once more when the
    /// viewer chose something else meanwhile: a choice is noted here before mpv is told of it, so
    /// mpv ends on the viewer's in every order.
    pub(crate) fn put_back(&self, generation: u64, mut apply: impl FnMut(&Chosen)) {
        let mut applied = None;
        while let Some(chosen) = self.of(generation) {
            if applied.as_ref() == Some(&chosen) {
                break;
            }
            apply(&chosen);
            applied = Some(chosen);
        }
    }

    /// The viewer chose another audio track for stream `generation`; call it before mpv is told.
    pub(crate) fn change_audio(&self, generation: u64, id: Option<i64>) {
        if let Some((_, chosen)) = self.lock().as_mut().filter(|(of, _)| *of == generation) {
            chosen.audio = id;
        }
    }

    /// The viewer chose another subtitle for stream `generation`; call it before mpv is told.
    pub(crate) fn change_subtitle(&self, generation: u64, subtitle: KeptSubtitle) {
        if let Some((_, chosen)) = self.lock().as_mut().filter(|(of, _)| *of == generation) {
            chosen.subtitle = Some(subtitle);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicI64, Ordering};
    use std::sync::Barrier;

    use super::*;

    fn with_audio(id: i64) -> Chosen {
        Chosen {
            audio: Some(id),
            subtitle: None,
        }
    }

    #[test]
    fn hand_on_gives_the_choice_to_the_reopened_stream_only() {
        let tracks = KeptTracks::default();
        tracks.keep(3, with_audio(2));
        tracks.hand_on(3, 4);
        assert_eq!(tracks.of(4), Some(with_audio(2)));
        assert_eq!(tracks.of(3), None);
        assert_eq!(tracks.of(5), None, "another video starts with nothing kept");
        tracks.hand_on(6, 7);
        assert_eq!(tracks.of(7), None, "stream 6 had left nothing");
    }

    #[test]
    fn hand_on_keeps_the_choice_through_attempts_that_never_loaded() {
        let tracks = KeptTracks::default();
        tracks.keep(1, with_audio(2));
        for generation in 1..20 {
            tracks.hand_on(generation, generation + 1);
        }
        assert_eq!(tracks.of(20), Some(with_audio(2)));
    }

    #[test]
    fn a_choice_made_while_the_stream_is_away_replaces_what_was_kept() {
        let tracks = KeptTracks::default();
        tracks.change_audio(1, Some(9));
        assert_eq!(tracks.of(1), None, "a stream that plays needs nothing kept");
        tracks.keep(1, with_audio(2));
        tracks.change_audio(1, Some(3));
        tracks.hand_on(1, 2);
        tracks.change_subtitle(1, KeptSubtitle::Own(7));
        tracks.change_subtitle(2, KeptSubtitle::Off);
        let chosen = tracks.of(2).expect("kept");
        assert_eq!(chosen.audio, Some(3));
        assert_eq!(chosen.subtitle, Some(KeptSubtitle::Off));
    }

    /// Interleaving: the end of an older stream is read after a newer one left its choice.
    #[test]
    fn keep_an_older_stream_heard_of_late_replaces_nothing() {
        let tracks = KeptTracks::default();
        tracks.keep(1, with_audio(1));
        tracks.hand_on(1, 2);
        tracks.keep(1, with_audio(5));
        assert_eq!(tracks.of(2), Some(with_audio(1)));
    }

    /// Interleaving: the viewer's pick reaches mpv just before the kept track does.
    #[test]
    fn a_pick_in_the_middle_of_the_putting_back_remains() {
        let tracks = KeptTracks::default();
        tracks.keep(1, with_audio(1));
        let mut playing = Vec::new();
        tracks.put_back(1, |chosen| {
            if playing.is_empty() {
                tracks.change_audio(1, Some(2));
                playing.push(2);
            }
            playing.push(chosen.audio.expect("kept"));
        });
        assert_eq!(playing, [2, 1, 2]);
    }

    /// Race: the same with real threads.
    #[test]
    fn a_pick_during_the_putting_back_always_remains() {
        for round in 0..2_000 {
            let tracks = KeptTracks::default();
            tracks.keep(1, with_audio(1));
            let mpv = AtomicI64::new(0);
            let play = |id: i64| mpv.store(id, Ordering::SeqCst);
            let together = Barrier::new(2);
            std::thread::scope(|scope| {
                scope.spawn(|| {
                    together.wait();
                    tracks.put_back(1, |chosen| play(chosen.audio.expect("kept")));
                });
                scope.spawn(|| {
                    together.wait();
                    tracks.change_audio(1, Some(2));
                    play(2);
                });
            });
            assert_eq!(mpv.load(Ordering::SeqCst), 2, "round {round}");
        }
    }
}
