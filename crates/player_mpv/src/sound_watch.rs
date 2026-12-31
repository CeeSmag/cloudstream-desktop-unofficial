//! Notices that the stream that plays has no sound at all.

use std::time::{Duration, Instant};

use player_api::MediaTrack;

use crate::audio_attacher::has_audio_track;
use crate::diagnostics_timer::DiagnosticsTimer;

/// How long a loaded stream shows no audio before that counts: some list theirs a moment later.
const SILENT_FOR: Duration = Duration::from_secs(2);

/// Whether nothing gives the loaded stream sound: it shows a picture, has no audio track of its
/// own, and no separate audio file can bring any. Audio the viewer turned off is still a track.
pub(crate) fn has_no_sound(tracks: &[MediaTrack], has_video: bool, files_can_help: bool) -> bool {
    has_video && !files_can_help && !has_audio_track(tracks)
}

/// Tells about a stream without sound, once for each stream.
pub(crate) struct SoundWatch {
    timer: DiagnosticsTimer,
    told: Option<u64>,
}

impl Default for SoundWatch {
    fn default() -> Self {
        Self {
            timer: DiagnosticsTimer::new(SILENT_FOR),
            told: None,
        }
    }
}

impl SoundWatch {
    /// Call about once a second with the loaded stream while it has no sound (`None` while it has,
    /// or while none is loaded). Returns true when it is time to say so.
    pub(crate) fn should_tell(&mut self, now: Instant, silent: Option<u64>) -> bool {
        let silent = silent.filter(|stream| self.told != Some(*stream));
        let is_due = self.timer.is_due(now, silent);
        if is_due {
            self.told = silent;
        }
        is_due
    }
}

#[cfg(test)]
mod tests {
    use player_api::TrackKind;

    use super::*;

    fn track(kind: TrackKind, external: bool) -> MediaTrack {
        MediaTrack {
            id: 1,
            kind,
            language: String::new(),
            title: String::new(),
            selected: false,
            external,
        }
    }

    #[test]
    fn a_picture_without_any_audio_has_no_sound() {
        assert!(has_no_sound(&[], true, false));
        assert!(has_no_sound(
            &[track(TrackKind::Subtitle, false)],
            true,
            false
        ));
        // A file that could not be added is still listed in the menu.
        assert!(has_no_sound(&[track(TrackKind::Audio, true)], true, false));
    }

    #[test]
    fn sound_of_its_own_or_on_its_way_and_audio_only_streams_are_fine() {
        let own = [track(TrackKind::Audio, false)];
        assert!(!has_no_sound(&own, true, false), "also when turned off");
        assert!(!has_no_sound(&[], true, true));
        assert!(!has_no_sound(&[], false, false), "no picture either");
    }

    #[test]
    fn a_silent_stream_is_told_once_and_only_after_a_moment() {
        let (mut watch, start) = (SoundWatch::default(), Instant::now());
        let after = |seconds| start + Duration::from_secs(seconds);
        assert!(!watch.should_tell(start, Some(1)));
        assert!(!watch.should_tell(after(1), Some(1)));
        assert!(watch.should_tell(after(2), Some(1)));
        assert!(!watch.should_tell(after(3), Some(1)));
        // An audio file is tried and fails: the viewer knows already.
        assert!(!watch.should_tell(after(4), None));
        assert!(!watch.should_tell(after(5), Some(1)));
        assert!(!watch.should_tell(after(9), Some(1)));
        assert!(!watch.should_tell(after(10), Some(2)));
        assert!(watch.should_tell(after(12), Some(2)), "the next stream");
    }

    #[test]
    fn audio_that_shows_up_a_moment_later_is_never_told() {
        let (mut watch, start) = (SoundWatch::default(), Instant::now());
        assert!(!watch.should_tell(start, Some(1)));
        assert!(!watch.should_tell(start + Duration::from_secs(1), None));
        assert!(!watch.should_tell(start + Duration::from_secs(9), None));
    }
}
