//! Syncs the open video's subtitles by themselves: hears where people speak in the sound the player
//! already holds and moves the subtitles to it, once that is proven (`docs/SUBTITLE_SYNC.md`).
//!
//! First the sound at hand is compared, with the video stopped. When that does not prove anything the
//! video goes on, and each minute that comes in is listened to and compared together with
//! everything before it, until the answer is certain either way.
//!
//! Nothing runs, and nothing is kept, while no sync is under way. A sync is stopped by everything
//! that makes its answer worthless: a cancel, another sync, a move by the viewer, another stream
//! or the end of playback. The proof is `SubtitleTiming`, which gives out one number per sync and
//! takes a delay only from the newest, under the same lock as every other change.

use std::path::{Path, PathBuf};
use std::sync::PoisonError;
use std::time::{Duration, Instant};

use player_api::{PlaybackState, SoundCopy, SubtitleDelay, TimeRange, VideoPlayer};
use subtitle_store::read_subtitle_lines;
use subtitle_sync::{judge, spoken_spans, Fix, Heard, Listener, Span, Verdict};

use crate::playback_service::PlaybackService;

/// Names one sync; the next one, and whatever else moves or ends the subtitles, makes it stale.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SyncTicket(pub(crate) u64);

/// What a sync is doing, for the viewer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SyncStage {
    /// Comparing the sound that is at hand.
    Listening,
    /// That was not enough: waiting for more of the film, with the video still stopped.
    ListeningToMore,
    /// Still not enough: the video can go on, and what comes in meanwhile is listened to.
    WhileWatching,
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
    /// The subtitle file it is for.
    pub(crate) file: PathBuf,
    pub(crate) delay: SubtitleDelay,
    /// The present delay stays when it is off by no more than this.
    pub(crate) unseen_ms: i64,
}

/// How long a sync waits.
#[derive(Debug, Clone, Copy)]
pub(crate) struct SyncPace {
    /// The video is stopped for no longer than this.
    pub(crate) stopped_for: Duration,
    /// Nothing more came in for this long: the host is done or too slow, and the video goes on.
    pub(crate) stalled_after: Duration,
    /// How often the player is asked how much more it holds.
    pub(crate) look_every: Duration,
}

impl SyncPace {
    const STANDARD: Self = Self {
        stopped_for: Duration::from_secs(15),
        stalled_after: Duration::from_secs(6),
        look_every: Duration::from_millis(200),
    };
}

/// The most sound listened to at a time: five minutes are 10 MB of samples and a hundred lines.
const LONGEST_MS: i64 = 5 * 60 * 1000;
/// How much more must have come in before it is worth comparing again.
const WORTH_MORE_MS: i64 = 45_000;
/// And when no more is coming, because the host rests or the cache is full.
const WORTH_THE_REST_MS: i64 = 10_000;
/// The same once the video goes on and nobody waits.
const WORTH_MORE_LATER_MS: i64 = 60_000;
/// Then nothing will be proven any more: with real films seven minutes were enough, and a
/// quarter of an hour for a file of another speed.
const MOST_LOOKS: usize = 25;
/// A difference nobody sees.
const UNSEEN_MS: i64 = 80;
/// The answer is good to a few hundredths of a second; the panel shows it without odd digits.
const ROUND_TO_MS: i64 = 10;

impl PlaybackService {
    /// Begins a sync and stops the one before it. For [`Self::sync_subtitles`].
    pub fn begin_subtitle_sync(&self) -> SyncTicket {
        self.subtitle_timing.begin_sync()
    }

    /// Stops the sync that runs, if one does. It ends within a fifth of a second.
    pub fn stop_subtitle_sync(&self) {
        self.subtitle_timing.end_sync();
    }

    /// Moves the subtitles in `file`, which must be the one that shows, to the voices of the film.
    /// Takes from a tenth of a second to minutes of watching; for a background thread.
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
            Ok(fix) => self.apply(fix),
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
    fn listen_until_proven(&self, spans: &[Span]) -> Result<Fix, SyncRefusal> {
        let player = &*self.service.player;
        let mut stopped = Some((ReadingOn { player }, Instant::now()));
        let mut listened = Listened::default();
        let mut refusal = SyncRefusal::NoSound;
        for _ in 0..MOST_LOOKS {
            refusal = match self.listen(spans, &mut listened) {
                Some(Verdict::Fits(fix)) => return Ok(fix),
                Some(Verdict::DoesNotFit) => return Err(SyncRefusal::DoesNotFit),
                Some(Verdict::TooFewLines) => SyncRefusal::TooFewLines,
                Some(Verdict::NoSpeech) => SyncRefusal::NoSpeech,
                Some(Verdict::Unsure) => SyncRefusal::Unsure,
                None => SyncRefusal::NoSound,
            };
            if let Some((_, since)) = &stopped {
                if self.wait_stopped(&listened, *since) {
                    continue;
                }
                stopped = None;
                tracing::info!("not sure yet: the subtitle sync goes on while the film is watched");
                (self.on_stage)(SyncStage::WhileWatching);
            }
            if !self.wait_while_watching(&listened) {
                break;
            }
        }
        Err(refusal)
    }

    /// Compares the lines with what was heard before and with the sound that has come in since.
    fn listen(&self, spans: &[Span], listened: &mut Listened) -> Option<Verdict> {
        let held = self.held()?;
        let (from_ms, wanted) = (listened.goes_on_at(&held), || self.is_wanted());
        listened.to_ms = held.end_ms;
        let player = &self.service.player;
        let copy = player.copy_sound(from_ms, LONGEST_MS, &wanted);
        let copy = copy
            .inspect_err(|error| tracing::info!(%error, "no sound to sync the subtitles by"))
            .ok()?;
        let new = hear(&copy);
        drop(copy);
        listened.to_ms = new.end_ms();
        listened.heard.add(new);
        let heard = &listened.heard;
        let answer = judge(spans, heard);
        let seconds = (heard.end_ms() - heard.start_ms) / 1000;
        tracing::info!(seconds, ?answer, "subtitles compared with the voices");
        Some(answer.verdict)
    }

    /// With the video stopped, has the player read on until enough more is held, or as much as
    /// there will be; false when that is next to nothing.
    fn wait_stopped(&self, listened: &Listened, since: Instant) -> bool {
        (self.on_stage)(SyncStage::ListeningToMore);
        if let Err(error) = self.service.player.read_ahead(Some(LONGEST_MS)) {
            tracing::warn!(%error, "the player does not read on");
        }
        let (mut most_ms, mut grew) = (0, Instant::now());
        while self.is_wanted() && since.elapsed() < self.pace.stopped_for {
            let new_ms = self.new_ms(listened);
            if new_ms >= WORTH_MORE_MS {
                return true;
            }
            if new_ms > most_ms {
                (most_ms, grew) = (new_ms, Instant::now());
            }
            let patience = match new_ms {
                WORTH_THE_REST_MS.. => self.pace.stalled_after / 4,
                _ => self.pace.stalled_after,
            };
            if grew.elapsed() > patience {
                break;
            }
            std::thread::sleep(self.pace.look_every);
        }
        self.new_ms(listened) >= WORTH_THE_REST_MS
    }

    /// Lets the viewer watch until enough more has come in; false when the sync is over.
    fn wait_while_watching(&self, listened: &Listened) -> bool {
        while self.is_wanted() && self.shows_file() {
            if self.new_ms(listened) >= WORTH_MORE_LATER_MS {
                return true;
            }
            std::thread::sleep(self.pace.look_every);
        }
        false
    }

    /// How much sound is held that was not listened to yet.
    fn new_ms(&self, listened: &Listened) -> i64 {
        let held = self.held();
        held.map_or(0, |held| held.end_ms - listened.goes_on_at(&held))
    }

    /// What is held of the stream around the position.
    fn held(&self) -> Option<TimeRange> {
        let status = self.service.player.status();
        let is_open = matches!(status.state, PlaybackState::Playing | PlaybackState::Paused);
        let mut held = status.downloaded.into_iter();
        held.find(|range| is_open && range.contains(status.position_ms))
    }

    fn shows_file(&self) -> bool {
        let shown = self.service.player.shown_subtitle_file();
        shown.is_some_and(|shown| Path::new(&shown.url) == self.file)
    }

    fn apply(&self, fix: Fix) -> SyncOutcome {
        let rounded = (fix.shift_ms as f64 / ROUND_TO_MS as f64).round() as i64 * ROUND_TO_MS;
        let found = FoundDelay {
            ticket: self.ticket,
            file: self.file.to_owned(),
            delay: SubtitleDelay::from_ms(rounded).at_speed(fix.speed),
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

/// What a sync has heard so far.
#[derive(Default)]
struct Listened {
    heard: Heard,
    /// The film time up to which the sound was taken, or tried to.
    to_ms: i64,
}

impl Listened {
    /// Where in the held sound the new part begins: after the last one, or all of it once the
    /// viewer is at another place.
    fn goes_on_at(&self, held: &TimeRange) -> i64 {
        if held.contains(self.to_ms) {
            self.to_ms
        } else {
            held.start_ms
        }
    }
}

/// Has the player read ahead as usual again once the video goes on, however that comes.
struct ReadingOn<'a> {
    player: &'a dyn VideoPlayer,
}

impl Drop for ReadingOn<'_> {
    fn drop(&mut self) {
        if let Err(error) = self.player.read_ahead(None) {
            tracing::warn!(%error, "the player keeps reading further ahead than usual");
        }
    }
}

#[cfg(test)]
#[path = "subtitle_auto_sync_tests.rs"]
mod tests;
