//! Syncs the open video's subtitles by themselves: hears where people speak in the sound the player
//! already holds and moves the subtitles to it, once that is proven (`docs/SUBTITLE_SYNC.md`).
//!
//! Nothing runs, and nothing is kept, while no sync is under way. A sync is stopped by everything
//! that makes its answer worthless: a cancel, another sync, a move by the viewer, another stream
//! or the end of playback. The proof is `SubtitleTiming`, which gives out one number per sync and
//! takes a delay only from the newest, under the same lock as every other change.

use std::path::Path;
use std::sync::PoisonError;
use std::time::{Duration, Instant};

use player_api::{PlaybackState, SoundCopy, SubtitleDelay};
use subtitle_store::read_subtitle_lines;
use subtitle_sync::{judge, spoken_spans, Heard, Listener, Span, Verdict};

use crate::playback_service::PlaybackService;

/// Names one sync; the next one, and whatever else moves or ends the subtitles, makes it stale.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SyncTicket(pub(crate) u64);

/// What a sync is doing, for the viewer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SyncStage {
    /// Comparing the sound that is at hand.
    Listening,
    /// That was not enough: waiting for more of the film.
    ListeningToMore,
}

/// How a sync ended. Only [`SyncOutcome::Moved`] changed anything.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SyncOutcome {
    /// The subtitles are shown with this delay now.
    Moved(SubtitleDelay),
    /// They were in time already.
    InTime,
    /// They were left as they were.
    Refused(SyncRefusal),
    /// It was stopped, or its video or subtitle is gone.
    Stopped,
}

/// Why the subtitles were left as they were.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SyncRefusal {
    /// The file could not be read or holds no lines.
    NoLines,
    /// Nothing of the sound could be had.
    NoSound,
    /// Nobody speaks in what was heard, or all the time.
    NoSpeech,
    /// Too few lines are shown there.
    TooFewLines,
    /// The lines run faster or slower than the film.
    OtherSpeed,
    /// The lines fit nowhere.
    DoesNotFit,
    /// Something fits, but not for sure.
    Unsure,
    /// A live channel: its subtitles come with it.
    Live,
    /// The player did not take the delay that was found.
    NotTaken,
}

/// The delay a sync found.
pub(crate) struct FoundDelay {
    pub(crate) ticket: SyncTicket,
    pub(crate) delay: SubtitleDelay,
    /// The present delay stays when it is off by no more than this.
    pub(crate) unseen_ms: i64,
}

/// How long a sync may listen and wait.
#[derive(Debug, Clone, Copy)]
pub(crate) struct SyncPace {
    /// After this no more sound is waited for.
    pub(crate) time_limit: Duration,
    /// How often the player is asked how much more it holds.
    pub(crate) look_every: Duration,
    /// Nothing more came in for this long: the host is done or too slow.
    pub(crate) stalled_after: Duration,
}

impl SyncPace {
    const STANDARD: Self = Self {
        time_limit: Duration::from_secs(40),
        look_every: Duration::from_millis(200),
        stalled_after: Duration::from_secs(6),
    };
}

/// The most sound listened to: five minutes are 10 MB of samples and a hundred lines.
const LONGEST_MS: i64 = 5 * 60 * 1000;
/// How much more must have come in before it is worth comparing again.
const WORTH_MORE_MS: i64 = 45_000;
/// A difference nobody sees.
const UNSEEN_MS: i64 = 80;
/// The answer is good to a few hundredths of a second; the panel shows it without odd digits.
const ROUND_TO_MS: i64 = 10;

impl PlaybackService {
    /// Begins a sync and stops the one before it. For [`Self::sync_subtitles`].
    pub fn begin_subtitle_sync(&self) -> SyncTicket {
        self.subtitle_timing.begin_sync()
    }

    /// Stops the sync that runs, if one does. It ends within a tenth of a second.
    pub fn stop_subtitle_sync(&self) {
        self.subtitle_timing.end_sync();
    }

    /// Moves the subtitles in `file`, which must be the one that shows, to the voices of the film.
    /// Takes from half a second to 40 s; for a background thread.
    pub fn sync_subtitles(
        &self,
        ticket: SyncTicket,
        file: &Path,
        on_stage: &dyn Fn(SyncStage),
    ) -> SyncOutcome {
        let run = SyncRun {
            service: self,
            ticket,
            file,
            on_stage,
            pace: SyncPace::STANDARD,
        };
        run.to_the_end()
    }

    fn plays_live(&self) -> bool {
        let active = self.active.lock().unwrap_or_else(PoisonError::into_inner);
        active
            .as_ref()
            .is_some_and(|active| active.item.kind.is_live())
    }
}

/// One sync under way.
struct SyncRun<'a> {
    service: &'a PlaybackService,
    ticket: SyncTicket,
    file: &'a Path,
    on_stage: &'a dyn Fn(SyncStage),
    pace: SyncPace,
}

impl SyncRun<'_> {
    #[tracing::instrument(level = "debug", skip_all)]
    fn to_the_end(&self) -> SyncOutcome {
        // One at a time: one that was just stopped still puts the player's reading ahead back.
        let _alone = self
            .service
            .subtitle_sync_alone
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let started = Instant::now();
        let outcome = self.outcome();
        tracing::info!(?outcome, took = ?started.elapsed(), "subtitle sync ended");
        outcome
    }

    fn is_wanted(&self) -> bool {
        self.service.subtitle_timing.is_newest_sync(self.ticket)
    }

    fn outcome(&self) -> SyncOutcome {
        if self.service.plays_live() {
            return SyncOutcome::Refused(SyncRefusal::Live);
        }
        (self.on_stage)(SyncStage::Listening);
        let spans = self.spoken_lines();
        if spans.is_empty() {
            return SyncOutcome::Refused(SyncRefusal::NoLines);
        }
        let found = self.listen_until_proven(&spans);
        if !self.is_wanted() || !self.shows_file() {
            return SyncOutcome::Stopped;
        }
        match found {
            Ok(shift_ms) => self.apply(shift_ms),
            Err(refusal) => SyncOutcome::Refused(refusal),
        }
    }

    fn spoken_lines(&self) -> Vec<Span> {
        let lines = read_subtitle_lines(self.file).unwrap_or_else(|error| {
            tracing::warn!(%error, "the subtitle's lines could not be read");
            Vec::new()
        });
        let lines = lines.iter();
        spoken_spans(lines.map(|line| (line.start_ms, line.end_ms, line.text.as_str())))
    }

    /// Listens to what is at hand, then to more and more of it, until the answer is certain.
    fn listen_until_proven(&self, spans: &[Span]) -> Result<i64, SyncRefusal> {
        let _reading_on = ReadingOn { run: self };
        let started = Instant::now();
        loop {
            let held_ms = self.held_ms();
            let refusal = match self.listen(spans) {
                Some(Verdict::Shift(shift_ms)) => return Ok(shift_ms),
                Some(Verdict::OtherSpeed) => return Err(SyncRefusal::OtherSpeed),
                Some(Verdict::DoesNotFit) => SyncRefusal::DoesNotFit,
                Some(Verdict::TooFewLines) => SyncRefusal::TooFewLines,
                Some(Verdict::NoSpeech) => SyncRefusal::NoSpeech,
                Some(Verdict::Unsure) => SyncRefusal::Unsure,
                None => SyncRefusal::NoSound,
            };
            if held_ms >= LONGEST_MS || !self.wait_for_more(held_ms, started) {
                return Err(refusal);
            }
        }
    }

    /// Compares the lines with the sound that is at hand now.
    fn listen(&self, spans: &[Span]) -> Option<Verdict> {
        let copy = self
            .service
            .player
            .copy_sound(LONGEST_MS, &|| self.is_wanted());
        let copy = copy
            .inspect_err(|error| tracing::info!(%error, "no sound to sync the subtitles by"))
            .ok()?;
        let heard = hear(&copy);
        drop(copy);
        let answer = judge(spans, &heard);
        let seconds = (heard.end_ms() - heard.start_ms) / 1000;
        tracing::info!(seconds, ?answer, "subtitles compared with the voices");
        Some(answer.verdict)
    }

    /// Lets the player read on until enough more is held; false when no more will come.
    fn wait_for_more(&self, held_ms: i64, started: Instant) -> bool {
        (self.on_stage)(SyncStage::ListeningToMore);
        if let Err(error) = self.service.player.read_ahead(Some(LONGEST_MS)) {
            tracing::warn!(%error, "the player does not read on");
            return false;
        }
        let wanted_ms = (held_ms + WORTH_MORE_MS).min(LONGEST_MS);
        let (mut most_ms, mut grew) = (held_ms, Instant::now());
        while self.is_wanted() && started.elapsed() < self.pace.time_limit {
            std::thread::sleep(self.pace.look_every);
            let now_ms = self.held_ms();
            if now_ms > most_ms {
                (most_ms, grew) = (now_ms, Instant::now());
            }
            if now_ms >= wanted_ms {
                return true;
            }
            if grew.elapsed() > self.pace.stalled_after {
                break;
            }
        }
        // What came in until then may still be worth a last look.
        self.is_wanted() && most_ms >= held_ms + WORTH_MORE_MS / 3
    }

    /// How much of the stream around the position is held.
    fn held_ms(&self) -> i64 {
        let status = self.service.player.status();
        let is_open = matches!(status.state, PlaybackState::Playing | PlaybackState::Paused);
        let around = status
            .downloaded
            .iter()
            .find(|range| range.contains(status.position_ms))
            .filter(|_| is_open);
        around.map_or(0, |range| range.end_ms - range.start_ms)
    }

    fn shows_file(&self) -> bool {
        let shown = self.service.player.shown_subtitle_file();
        shown.is_some_and(|shown| Path::new(&shown.url) == self.file)
    }

    fn apply(&self, shift_ms: i64) -> SyncOutcome {
        let rounded = (shift_ms as f64 / ROUND_TO_MS as f64).round() as i64 * ROUND_TO_MS;
        let found = FoundDelay {
            ticket: self.ticket,
            delay: SubtitleDelay::from_ms(rounded),
            unseen_ms: UNSEEN_MS,
        };
        let timing = &self.service.subtitle_timing;
        timing
            .finish_sync(&*self.service.player, found)
            .unwrap_or_else(|error| {
                tracing::warn!(%error, "the player did not take the subtitle delay");
                SyncOutcome::Refused(SyncRefusal::NotTaken)
            })
    }
}

fn hear(copy: &SoundCopy) -> Heard {
    let mut listener = Listener::new(copy.start_ms);
    listener.hear(&copy.samples);
    listener.finish()
}

/// Has the player read ahead as usual again, however the sync ends.
struct ReadingOn<'a> {
    run: &'a SyncRun<'a>,
}

impl Drop for ReadingOn<'_> {
    fn drop(&mut self) {
        if let Err(error) = self.run.service.player.read_ahead(None) {
            tracing::warn!(%error, "the player keeps reading further ahead than usual");
        }
    }
}

#[cfg(test)]
#[path = "subtitle_auto_sync_tests.rs"]
mod tests;
