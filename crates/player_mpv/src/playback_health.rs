//! How well one stream plays: when its first picture came, how many frames never reached the
//! screen, and whether this PC keeps up at all.
//!
//! Pure: the event thread hands in a reading about once a second and the clock, so the rules are
//! tested without a player.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

/// How often the counters are read. They are cheap, but not free, and the rule needs no more.
const SAMPLE_EVERY: Duration = Duration::from_secs(1);
/// How long a stream must stutter before the PC is said not to keep up: a jump, a source switch
/// or a busy moment drops frames too, and those pass by themselves.
const JUDGED_OVER: Duration = Duration::from_secs(10);
/// The share of frames lost over [`JUDGED_OVER`] that is plainly visible as stutter.
const LOST_SHARE: f64 = 0.10;
/// A stream that loses this share in every one of [`SEVERE_FOR`] seconds in a row is not a passing
/// moment: a jump or a busy second loses many frames once, not again and again.
const SEVERE_SHARE: f64 = 0.15;
/// Seconds in a row for [`SEVERE_SHARE`]; the viewer has seen enough by then.
const SEVERE_FOR: usize = 4;
/// Assumed when the stream does not say its frame rate: the lowest common one, so an unknown
/// rate is judged by the fewest frames.
const ASSUMED_FPS: f64 = 24.0;
/// Samples kept: one per second over the judged stretch, both ends included.
const MAX_SAMPLES: usize = 11;

/// What the player says about the current stream at one moment.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub(crate) struct HealthReading {
    /// Frames of this stream that were never shown, decoder and output together.
    pub(crate) dropped: u64,
    /// Frames shown late.
    pub(crate) late: u64,
    /// The stream's own frame rate, when known.
    pub(crate) fps: Option<f64>,
    /// Pictures should be moving: not paused, not waiting for data.
    pub(crate) is_playing: bool,
}

/// The figures of a stream that is over, for the log.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct HealthReport {
    pub(crate) generation: u64,
    /// From opening the stream to its first position.
    pub(crate) first_picture_ms: Option<u128>,
    pub(crate) dropped: u64,
    pub(crate) late: u64,
    pub(crate) kept_up: bool,
}

/// Follows the stream the player has open.
#[derive(Debug, Default)]
pub(crate) struct PlaybackHealth {
    current: Option<Current>,
}

#[derive(Debug)]
struct Current {
    generation: u64,
    opened: Instant,
    first_picture: Option<Duration>,
    latest: HealthReading,
    next_sample: Instant,
    samples: VecDeque<(Instant, u64)>,
    fell_behind: bool,
}

impl PlaybackHealth {
    /// Tells which stream is open; returns the figures of the one it replaced.
    pub(crate) fn follow(&mut self, now: Instant, open: Option<u64>) -> Option<HealthReport> {
        if self.current.as_ref().map(|stream| stream.generation) == open {
            return None;
        }
        let ended = self.current.take().map(Current::report);
        self.current = open.map(|generation| Current::new(generation, now));
        ended
    }

    /// Notes that the stream has a position, which it has from its first picture on.
    pub(crate) fn note_position(&mut self, now: Instant) {
        if let Some(stream) = &mut self.current {
            let opened = stream.opened;
            stream
                .first_picture
                .get_or_insert_with(|| now.saturating_duration_since(opened));
        }
    }

    /// Whether the counters should be read now.
    pub(crate) fn wants_sample(&self, now: Instant) -> bool {
        self.current
            .as_ref()
            .is_some_and(|stream| now >= stream.next_sample)
    }

    /// Takes a reading. True when the PC turns out not to keep up; the judging then starts anew.
    pub(crate) fn add_sample(&mut self, now: Instant, reading: HealthReading) -> bool {
        self.current
            .as_mut()
            .is_some_and(|stream| stream.add_sample(now, reading))
    }
}

impl Current {
    fn new(generation: u64, now: Instant) -> Self {
        Self {
            generation,
            opened: now,
            first_picture: None,
            latest: HealthReading::default(),
            next_sample: now,
            samples: VecDeque::with_capacity(MAX_SAMPLES),
            fell_behind: false,
        }
    }

    fn report(self) -> HealthReport {
        HealthReport {
            generation: self.generation,
            first_picture_ms: self.first_picture.map(|time| time.as_millis()),
            dropped: self.latest.dropped,
            late: self.latest.late,
            kept_up: !self.fell_behind,
        }
    }

    fn add_sample(&mut self, now: Instant, reading: HealthReading) -> bool {
        self.next_sample = now + SAMPLE_EVERY;
        self.latest = reading;
        if !reading.is_playing {
            // Frames lost around a pause, a jump or a wait say nothing about the PC.
            self.samples.clear();
            return false;
        }
        if self.samples.len() >= MAX_SAMPLES {
            self.samples.pop_front();
        }
        self.samples.push_back((now, reading.dropped));
        if !self.stutters(now, reading) {
            return false;
        }
        self.fell_behind = true;
        self.samples.clear();
        true
    }

    fn stutters(&self, now: Instant, reading: HealthReading) -> bool {
        let fps = reading
            .fps
            .filter(|fps| fps.is_finite() && *fps > 0.0)
            .unwrap_or(ASSUMED_FPS);
        self.stutters_badly(fps)
            || self.samples.front().is_some_and(|first| {
                now.saturating_duration_since(first.0) >= JUDGED_OVER
                    && lost_share(*first, (now, reading.dropped), fps) >= LOST_SHARE
            })
    }

    /// Whether each of the last [`SEVERE_FOR`] seconds lost [`SEVERE_SHARE`] of its frames.
    fn stutters_badly(&self, fps: f64) -> bool {
        let newest_first = self.samples.iter().rev();
        let steps = newest_first.clone().skip(1).zip(newest_first);
        self.samples.len() > SEVERE_FOR
            && steps
                .take(SEVERE_FOR)
                .all(|(before, after)| lost_share(*before, *after, fps) >= SEVERE_SHARE)
    }
}

/// The share of a stream's frames that was lost between two samples.
fn lost_share(before: (Instant, u64), after: (Instant, u64), fps: f64) -> f64 {
    let seconds = after.0.saturating_duration_since(before.0).as_secs_f64();
    let lost = after.1.saturating_sub(before.1) as f64;
    if seconds > 0.0 {
        lost / (fps * seconds)
    } else {
        0.0
    }
}

impl HealthReport {
    /// One line per stream; a warning when the PC did not keep up.
    pub(crate) fn log(&self) {
        let first_picture_ms = self
            .first_picture_ms
            .map_or_else(|| "none".to_owned(), |ms| ms.to_string());
        if self.kept_up {
            tracing::info!(
                generation = self.generation,
                first_picture_ms,
                dropped_frames = self.dropped,
                late_frames = self.late,
                "playback health"
            );
        } else {
            tracing::warn!(
                generation = self.generation,
                first_picture_ms,
                dropped_frames = self.dropped,
                late_frames = self.late,
                "playback health: this PC did not keep up with the stream"
            );
        }
    }
}

#[cfg(test)]
#[path = "playback_health_tests.rs"]
mod tests;
