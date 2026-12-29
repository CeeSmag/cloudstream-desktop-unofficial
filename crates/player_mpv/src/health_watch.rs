//! The event thread's watch over how well the open stream plays: it reads the player's counters
//! (`playback_health` judges them) and carries out what `playback_relief` decides.

use std::time::Instant;

use player_api::{PlaybackState, PlayerNotice};

use crate::event_worker::EventWorker;
use crate::late_pictures::LatePictures;
use crate::playback_health::{HealthReading, PlaybackHealth};
use crate::playback_relief::{PlaybackRelief, Step};
use crate::video_outputs::hand_size_to_mpv;

/// What is known about the stream that is open.
#[derive(Default)]
pub(crate) struct HealthWatch {
    health: PlaybackHealth,
    relief: PlaybackRelief,
    late_pictures: LatePictures,
    /// The processor decodes the video, as of the last reading of the counters.
    is_on_processor: bool,
}

impl EventWorker {
    /// Follows how well the open stream plays, and logs its figures once it is over.
    pub(crate) fn watch_health(&self, watch: &mut HealthWatch, open: Option<u64>) {
        let now = Instant::now();
        if let Some(report) = watch.health.follow(now, open) {
            report.log();
            self.start_with_full_pictures(&mut watch.relief);
        }
        let status = self.tracker.snapshot();
        if status.position_ms > 0 {
            watch.health.note_position(now);
        }
        self.treat_late_pictures(watch);
        if watch.relief.wants_full_again(now) {
            tracing::info!("trying the pictures at their full size again");
            self.draw_smaller(false);
        }
        if !watch.health.wants_sample(now) {
            return;
        }
        watch.is_on_processor = self.decoder().as_deref() == Some("no");
        let is_playing = status.state == PlaybackState::Playing && !status.is_buffering;
        if watch.health.add_sample(now, self.read_health(is_playing)) {
            self.relieve(&mut watch.relief, now, open);
        }
    }

    /// The player is closing: the stream it still had open gets its line too.
    pub(crate) fn end_health_watch(mut watch: HealthWatch) {
        if let Some(report) = watch.health.follow(Instant::now(), None) {
            report.log();
        }
    }

    fn treat_late_pictures(&self, watch: &mut HealthWatch) {
        let ahead = watch
            .is_on_processor
            .then(|| self.handle.get_double("avsync"))
            .flatten();
        let next = watch.late_pictures.next(watch.is_on_processor, ahead);
        if next == watch.late_pictures {
            return;
        }
        watch.late_pictures = next;
        tracing::debug!(?next, ahead, "late pictures");
        if let Err(error) = self.handle.set_property("framedrop", next.framedrop()) {
            tracing::warn!(%error, ?next, "mpv did not change how it treats late pictures");
        }
    }

    /// What decodes the video: `no` for the processor, `None` while there is none.
    fn decoder(&self) -> Option<String> {
        self.handle.get_string("hwdec-current")
    }

    fn start_with_full_pictures(&self, relief: &mut PlaybackRelief) {
        if std::mem::take(relief).is_smaller() {
            self.draw_smaller(false);
        }
    }

    /// The stream stutters: draws smaller pictures, or tells the viewer.
    fn relieve(&self, relief: &mut PlaybackRelief, now: Instant, open: Option<u64>) {
        let decoder = self.decoder();
        let step = relief.fell_behind(now, self.can_draw_smaller(decoder.as_deref()));
        if step != Step::default() {
            tracing::warn!(
                generation = open,
                decoder,
                smaller_pictures = step.smaller,
                "this PC does not keep up with the stream"
            );
        }
        if let Some(smaller) = step.smaller {
            self.draw_smaller(smaller);
        }
        if step.tell {
            self.notice
                .raise(open.unwrap_or_default(), PlayerNotice::CannotKeepUp);
        }
    }

    /// Whether drawing is what this PC may be too slow for: the graphics card decodes, and its
    /// pictures go to an output that can enlarge them.
    fn can_draw_smaller(&self, decoder: Option<&str>) -> bool {
        let is_decoded_by_card = decoder.is_some_and(|name| name != "no");
        is_decoded_by_card && self.picture_size.can_be_smaller()
    }

    fn draw_smaller(&self, smaller: bool) {
        self.picture_size.set_smaller(smaller);
        if self
            .direct
            .as_ref()
            .is_some_and(|direct| direct.is_in_use())
        {
            hand_size_to_mpv(&self.picture_size, &self.handle);
        }
        // The app's own texture follows with the next picture (`mpv_gl_output`).
    }

    fn read_health(&self, is_playing: bool) -> HealthReading {
        let counter = |name: &str| {
            self.handle
                .get_string(name)
                .and_then(|value| value.trim().parse::<u64>().ok())
                .unwrap_or(0)
        };
        HealthReading {
            dropped: counter("frame-drop-count") + counter("decoder-frame-drop-count"),
            late: counter("vo-delayed-frame-count"),
            fps: self.handle.get_double("container-fps"),
            is_playing,
        }
    }
}
