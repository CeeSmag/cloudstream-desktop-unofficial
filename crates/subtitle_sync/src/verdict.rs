//! Decides whether a shift is proven. A wrong shift is worse than none, so everything that is not
//! proven is refused, with the reason.

use crate::evidence::Evidence;
use crate::groups::{agreement, groups};
use crate::heard::Heard;
use crate::lines::Span;
use crate::search::{best_shift, curve, peak, Peak, MAX_SHIFT_MS};

/// What came out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    /// The lines fit the voices when they show this much later (below zero: earlier).
    Shift(i64),
    /// They fit only when they also run faster or slower: made for a video of another speed.
    OtherSpeed,
    /// They do not fit these voices anywhere, although there was enough to compare.
    DoesNotFit,
    /// Too few lines fall where people talk in the sound that was heard.
    TooFewLines,
    /// Hardly any voices were heard, or one that never stops.
    NoSpeech,
    /// Something fits, but not well enough to be sure.
    Unsure,
}

/// The numbers behind a verdict, for the log.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Measure {
    /// How many lines show where people talk.
    pub lines: usize,
    /// How far the best shift stands above the middle of all shifts, in standard deviations.
    pub height: f32,
    /// How far it stands above the next best one.
    pub lead: f32,
    /// The share of groups of lines that agree with it.
    pub agreement: f32,
    /// How many of the three parts of the sound have the same best shift on their own.
    pub parts: usize,
    /// The best height at another speed.
    pub other_speed: f32,
    /// The best shift, proven or not.
    pub shift_ms: i64,
}

/// A verdict and what it rests on.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Answer {
    /// What came out.
    pub verdict: Verdict,
    /// Why.
    pub measure: Measure,
}

/// Fewer lines than this prove nothing.
const MIN_LINES: usize = 15;
/// Chance peaks of other films stayed below 7 on made-up scenes. Real films are not measured yet, so
/// this keeps a distance to that; where it refuses, more sound mostly settles it.
const MIN_HEIGHT: f32 = 8.0;
const MIN_LEAD: f32 = 3.0;
const MIN_AGREEMENT: f32 = 0.6;
/// Parts of the sound that find the same shift without the others count as one.
const SAME_SHIFT_MS: i64 = 250;
const PARTS: usize = 3;
const MIN_PARTS: usize = 2;
/// With this many lines and no height, the file is for another film.
const LINES_TO_REFUSE: usize = 40;
const HEIGHT_OF_NOTHING: f32 = 5.0;
/// The voice detector says so this much after a voice starts, measured on clean speech whose
/// lines start with it.
const DETECTOR_DELAY_MS: i64 = 32;
/// How much better another speed must fit to be the reason.
const SPEED_GAIN: f32 = 1.2;

/// Speeds a file may run at against the video: made for 25 pictures a second and shown at 24 or
/// 23.976, and the other way round. A thousandth (24 against 23.976) does not show in minutes.
const SPEEDS: [f64; 4] = [25.0 / 24.0, 25.0 / 23.976, 24.0 / 25.0, 23.976 / 25.0];

/// Compares when `lines` show (by the file's own times, in time order) with what was heard.
pub fn judge(lines: &[Span], heard: &Heard) -> Answer {
    let evidence = Evidence::new(heard);
    if evidence.is_flat() {
        return Answer {
            verdict: Verdict::NoSpeech,
            measure: Measure::default(),
        };
    }
    let mut measure = measure(&evidence, lines, heard);
    let other = best_other_speed(&evidence, lines, heard);
    measure.other_speed = other.as_ref().map_or(0.0, |(height, _)| *height);
    let is_better = measure.other_speed > measure.height * SPEED_GAIN;
    let verdict = match other {
        Some((_, lines)) if is_better && is_proven(&self::measure(&evidence, &lines, heard)) => {
            Verdict::OtherSpeed
        }
        _ => verdict(&measure, is_better),
    };
    Answer { verdict, measure }
}

/// The height and the lines at the speed that fits best, the plain one left out.
fn best_other_speed(
    evidence: &Evidence,
    lines: &[Span],
    heard: &Heard,
) -> Option<(f32, Vec<Span>)> {
    SPEEDS
        .iter()
        .filter_map(|speed| {
            let faster: Vec<Span> = lines.iter().map(|line| line.at_speed(*speed)).collect();
            let peak = best(evidence, &within_reach(&faster, heard))?;
            Some((peak.height, faster))
        })
        .max_by(|a, b| a.0.total_cmp(&b.0))
}

fn best(evidence: &Evidence, lines: &[Span]) -> Option<Peak> {
    peak(&curve(evidence, lines))
}

fn measure(evidence: &Evidence, lines: &[Span], heard: &Heard) -> Measure {
    let near = within_reach(lines, heard);
    let Some(peak) = best(evidence, &near) else {
        return Measure::default();
    };
    let is_heard = |line: &Span| {
        line.end_ms + peak.shift_ms > heard.start_ms
            && line.start_ms + peak.shift_ms < heard.end_ms()
    };
    let shown: Vec<Span> = near.iter().copied().filter(is_heard).collect();
    let is_same = |shift_ms: &i64| (shift_ms - peak.shift_ms).abs() <= SAME_SHIFT_MS;
    let parts = heard
        .split(PARTS)
        .iter()
        .filter_map(|part| best_shift(&Evidence::new(part), &within_reach(&near, part)))
        .filter(is_same)
        .count();
    Measure {
        lines: evidence.fit(&shown, peak.shift_ms).lines,
        height: peak.height,
        lead: peak.lead,
        agreement: agreement(&groups(evidence, &shown, peak.shift_ms)),
        parts,
        other_speed: 0.0,
        shift_ms: peak.shift_ms - DETECTOR_DELAY_MS,
    }
}

fn is_proven(measure: &Measure) -> bool {
    measure.lines >= MIN_LINES
        && measure.height >= MIN_HEIGHT
        && measure.lead >= MIN_LEAD
        && measure.agreement >= MIN_AGREEMENT
        && measure.parts >= MIN_PARTS
}

fn verdict(measure: &Measure, fits_better_at_another_speed: bool) -> Verdict {
    if measure.lines < MIN_LINES {
        Verdict::TooFewLines
    } else if is_proven(measure) && !fits_better_at_another_speed {
        Verdict::Shift(measure.shift_ms)
    } else if measure.lines >= LINES_TO_REFUSE && measure.height < HEIGHT_OF_NOTHING {
        Verdict::DoesNotFit
    } else {
        Verdict::Unsure
    }
}

/// The lines that some shift brings into the sound.
fn within_reach(lines: &[Span], heard: &Heard) -> Vec<Span> {
    lines
        .iter()
        .copied()
        .filter(|line| {
            line.end_ms.saturating_add(MAX_SHIFT_MS) > heard.start_ms
                && line.start_ms.saturating_sub(MAX_SHIFT_MS) < heard.end_ms()
        })
        .collect()
}

#[cfg(test)]
#[path = "verdict_tests.rs"]
mod tests;
