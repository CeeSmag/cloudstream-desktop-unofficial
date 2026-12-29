//! How well the subtitle's lines fit the voices for every shift tried.
//!
//! Two questions, as lapse asks them (see the crate's head): do people speak while a line shows, and does somebody
//! start to speak when a line starts? Running totals answer both for one shift with a few
//! additions per line, so thousands of shifts cost milliseconds.

use crate::heard::{Heard, STEP_MS};
use crate::lines::Span;

/// Talk that comes and goes slower than this says nothing about single lines and is taken out.
const SLOW_STEPS: usize = 20_000 / STEP_MS as usize;
/// With less voice than this in the `SLOW_STEPS` around it (0.8 of 20 seconds), a line lies where
/// nobody talks for a while: there it neither fits nor fails, and says nothing.
const TALKATIVE: f32 = 0.04;
/// From this score on a step counts as voice.
const VOICE: u8 = 128;
/// A start of speech: quiet for this long, then voice for this long.
const START_STEPS: usize = 320 / STEP_MS as usize;
/// How far a line's start may be from the voice's and still count, less the farther.
const START_REACH_STEPS: i64 = 160 / STEP_MS;

/// What was heard, prepared for trying shifts.
pub(crate) struct Evidence {
    start_ms: i64,
    steps: usize,
    /// Running totals of the voice without its slow changes: `talk[n]` sums the first `n` steps.
    talk: Vec<f32>,
    /// How strongly speech starts at each step, spread over the reach.
    starts: Vec<f32>,
    /// Whether people talk around each step.
    is_talkative: Vec<bool>,
    /// Spread of the two signals, to judge a sum by.
    talk_spread: f32,
    starts_spread: f32,
}

/// The two answers for one shift, each in units of what chance would give for as many lines.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Fit {
    pub(crate) talk: f32,
    pub(crate) starts: f32,
    /// How many lines show where people talk.
    pub(crate) lines: usize,
}

impl Evidence {
    pub(crate) fn new(heard: &Heard) -> Self {
        let voice: Vec<f32> = heard.voice.iter().map(|v| f32::from(*v) / 255.0).collect();
        let raw = running_total(&voice);
        let steps = voice.len();
        let around: Vec<f32> = (0..steps)
            .map(|at| mean_around(&raw, at, SLOW_STEPS))
            .collect();
        let lively: Vec<f32> = voice.iter().zip(&around).map(|(v, a)| v - a).collect();
        let voiced = running_total(&heard.voice.iter().map(is_voice).collect::<Vec<_>>());
        let is_talkative = (0..steps).map(|at| mean_around(&voiced, at, SLOW_STEPS) >= TALKATIVE);
        let rises: Vec<f32> = (0..steps).map(|at| rise_at(&raw, at)).collect();
        let starts: Vec<f32> = (0..steps).map(|at| near(&rises, at)).collect();
        Self {
            start_ms: heard.start_ms,
            steps,
            talk_spread: spread(&lively),
            starts_spread: spread(&starts),
            talk: running_total(&lively),
            starts,
            is_talkative: is_talkative.collect(),
        }
    }

    /// Whether there is anything to compare with: voices that come and go.
    pub(crate) fn is_flat(&self) -> bool {
        self.talk_spread < 0.02 || self.starts_spread < 0.005
    }

    /// The fit of `lines` (film times) moved by `shift_ms`.
    pub(crate) fn fit(&self, lines: &[Span], shift_ms: i64) -> Fit {
        let (mut talk, mut shown, mut starts, mut started) = (0.0, 0usize, 0.0, 0usize);
        let mut count = 0;
        for line in lines {
            let start = self.step_at(line.start_ms + shift_ms);
            let end = self.step_at(line.end_ms + shift_ms);
            let (from, to) = (self.inside(start), self.inside(end));
            if to > from {
                talk += total_at(&self.talk, to) - total_at(&self.talk, from);
                shown += to - from;
                count += usize::from(self.is_talkative_at((from + to) / 2));
            }
            if let Some(rise) = usize::try_from(start)
                .ok()
                .and_then(|at| self.starts.get(at))
            {
                starts += rise;
                started += 1;
            }
        }
        let share = shown as f32 / self.steps.max(1) as f32;
        let talk_chance = self.talk_spread * (shown as f32 * (1.0 - share)).max(1.0).sqrt();
        let starts_chance = self.starts_spread * (started.max(1) as f32).sqrt();
        Fit {
            talk: talk / talk_chance.max(f32::MIN_POSITIVE),
            starts: starts / starts_chance.max(f32::MIN_POSITIVE),
            lines: count,
        }
    }

    fn is_talkative_at(&self, step: usize) -> bool {
        self.is_talkative.get(step).copied().unwrap_or(false)
    }

    fn step_at(&self, film_ms: i64) -> i64 {
        (film_ms - self.start_ms).div_euclid(STEP_MS)
    }

    fn inside(&self, step: i64) -> usize {
        usize::try_from(step).unwrap_or(0).min(self.steps)
    }
}

fn is_voice(score: &u8) -> f32 {
    f32::from(u8::from(*score >= VOICE))
}

fn running_total(values: &[f32]) -> Vec<f32> {
    let mut sum = 0.0;
    std::iter::once(0.0)
        .chain(values.iter().map(|value| {
            sum += f64::from(*value);
            sum as f32
        }))
        .collect()
}

fn total_at(totals: &[f32], at: usize) -> f32 {
    totals.get(at).or(totals.last()).copied().unwrap_or(0.0)
}

fn mean_between(totals: &[f32], from: usize, to: usize) -> f32 {
    let to = to.min(totals.len().saturating_sub(1));
    if to <= from {
        return 0.0;
    }
    (total_at(totals, to) - total_at(totals, from)) / (to - from) as f32
}

fn mean_around(totals: &[f32], at: usize, reach: usize) -> f32 {
    mean_between(totals, at.saturating_sub(reach / 2), at + reach / 2)
}

/// How much more voice there is after step `at` than before it.
fn rise_at(totals: &[f32], at: usize) -> f32 {
    mean_between(totals, at, at + START_STEPS)
        - mean_between(totals, at.saturating_sub(START_STEPS), at)
}

/// The rise around `at`, the nearest counting most, so a line may start a little off.
fn near(rises: &[f32], at: usize) -> f32 {
    let (mut sum, mut weights) = (0.0, 0.0);
    for off in -START_REACH_STEPS..=START_REACH_STEPS {
        let weight = 1.0 - off.unsigned_abs() as f32 / (START_REACH_STEPS + 1) as f32;
        let rise = at
            .checked_add_signed(off as isize)
            .and_then(|at| rises.get(at));
        sum += weight * rise.copied().unwrap_or(0.0);
        weights += weight;
    }
    sum / weights
}

fn spread(values: &[f32]) -> f32 {
    let count = values.len().max(1) as f32;
    let mean = values.iter().sum::<f32>() / count;
    (values.iter().map(|v| (v - mean).powi(2)).sum::<f32>() / count).sqrt()
}
