//! Decides whether a shift is proven. A wrong shift is worse than none, so everything that is not
//! proven is refused, with the reason.

use crate::evidence::Evidence;
use crate::groups::agreement;
use crate::heard::Heard;
use crate::lines::Span;
use crate::search::{curve, peak, Peak, MAX_SHIFT_MS};

/// What came out.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Verdict {
    /// The lines fit the voices when their times are changed like this.
    Fits(Fix),
    /// They do not fit these voices anywhere, although there was plenty to compare.
    DoesNotFit,
    /// Too few lines fall where people talk in the sound that was heard.
    TooFewLines,
    /// Hardly any voices were heard, or one that never stops.
    NoSpeech,
    /// Something fits, but not well enough to be sure.
    Unsure,
}

/// What puts the lines in time: one that the file shows at `t` belongs to `t * speed + shift_ms`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Fix {
    /// How much later the lines must show, below zero earlier.
    pub shift_ms: i64,
    /// 1, or how much longer than its file the film runs.
    pub speed: f64,
}

/// The numbers behind a verdict, for the log.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Measure {
    /// How many lines show where people talk.
    pub lines: usize,
    /// How far the best shift stands above all others, in standard deviations.
    pub clearness: f32,
    /// How much clearer it is than the best one at any other speed.
    pub ahead: f32,
    /// The share of groups of lines with nothing against it.
    pub agreement: f32,
    /// What fits best, proven or not.
    pub best: Fix,
}

/// A verdict and what it rests on.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Answer {
    /// What came out.
    pub verdict: Verdict,
    /// Why; `None` when there was nothing to compare.
    pub measure: Option<Measure>,
}

/// Fewer lines than this prove nothing.
const MIN_LINES: usize = 8;
/// In 21 000 tries with files that do not belong the nearest stayed 1.9 below what is asked, and each
/// step of one is reached by about four in ten (`docs/SUBTITLE_SYNC.md`).
const MIN_CLEARNESS: f32 = 12.0;
/// Fewer lines than this must fit still better, by `EACH_LINE_LESS`: they can fit a wrong place by
/// chance. Eleven once did, in a real scene, with a clearness of 13; here they need 16.5.
const ENOUGH_LINES: usize = 20;
const EACH_LINE_LESS: f32 = 0.5;
const MIN_AGREEMENT: f32 = 0.75;
/// With this many lines and less than this clearness, the file is for another film.
const LINES_TO_REFUSE: usize = 60;
const CLEARNESS_OF_NOTHING: f32 = 7.0;
/// The voice detector says so this much after a voice starts, measured on clean speech whose
/// lines start with it.
const DETECTOR_DELAY_MS: i64 = 32;

/// Speeds a file may need: 1, and those of files made for 25 pictures a second and shown at 24 or
/// 23.976, and the other way round. A thousandth (24 against 23.976) does not show in minutes.
const SPEEDS: [f64; 5] = [1.0, 25.0 / 24.0, 25.0 / 23.976, 24.0 / 25.0, 23.976 / 25.0];
/// How much clearer the best speed must be than every other.
const MIN_AHEAD: f32 = 3.0;
/// For another speed than 1 both must be more: of two that differ by a thousandth the wrong one is a
/// second off after a quarter of an hour. In 60 000 tries it was ahead by 4.2 at the most, and after
/// 18 minutes of sound no more.
const MIN_AHEAD_STRETCHED: f32 = 6.0;
const MIN_LINES_STRETCHED: usize = 40;

/// The lines at one speed and the shift that fits them best.
struct Try {
    speed: f64,
    lines: Vec<Span>,
    peak: Peak,
}

/// Compares when `lines` show (by the file's own times, in time order) with what was heard.
pub fn judge(lines: &[Span], heard: &Heard) -> Answer {
    let evidence = Evidence::new(heard);
    let none = |verdict| Answer {
        verdict,
        measure: None,
    };
    if evidence.is_flat() {
        return none(Verdict::NoSpeech);
    }
    let tries = SPEEDS.iter().filter_map(|speed| {
        let lines = within_reach(lines, *speed, heard);
        let peak = peak(&curve(&evidence, &lines))?;
        Some(Try {
            speed: *speed,
            lines,
            peak,
        })
    });
    let mut tries: Vec<Try> = tries.collect();
    tries.sort_by(|a, b| b.peak.clearness().total_cmp(&a.peak.clearness()));
    let mut tries = tries.into_iter();
    let Some(best) = tries.next() else {
        return none(Verdict::TooFewLines);
    };
    let next = tries.next().map_or(0.0, |next| next.peak.clearness());
    let measure = measure(&evidence, &best, next, heard);
    Answer {
        verdict: verdict(&measure),
        measure: Some(measure),
    }
}

fn measure(evidence: &Evidence, best: &Try, next: f32, heard: &Heard) -> Measure {
    let shift_ms = best.peak.shift_ms;
    let is_heard = |line: &Span| {
        line.end_ms + shift_ms > heard.start_ms && line.start_ms + shift_ms < heard.end_ms()
    };
    let shown: Vec<Span> = best.lines.iter().copied().filter(is_heard).collect();
    let clearness = best.peak.clearness();
    Measure {
        lines: evidence.fit(&shown, shift_ms).lines,
        clearness,
        ahead: clearness - next,
        agreement: agreement(evidence, &shown, shift_ms),
        best: Fix {
            shift_ms: shift_ms - DETECTOR_DELAY_MS,
            speed: best.speed,
        },
    }
}

fn verdict(measure: &Measure) -> Verdict {
    let (min_lines, min_ahead) = if measure.best.speed == 1.0 {
        (MIN_LINES, MIN_AHEAD)
    } else {
        (MIN_LINES_STRETCHED, MIN_AHEAD_STRETCHED)
    };
    if measure.lines < MIN_LINES {
        Verdict::TooFewLines
    } else if measure.lines >= min_lines
        && measure.ahead >= min_ahead
        && measure.clearness >= clearness_needed(measure.lines)
        && measure.agreement >= MIN_AGREEMENT
    {
        Verdict::Fits(measure.best)
    } else if measure.lines >= LINES_TO_REFUSE && measure.clearness < CLEARNESS_OF_NOTHING {
        Verdict::DoesNotFit
    } else {
        Verdict::Unsure
    }
}

fn clearness_needed(lines: usize) -> f32 {
    MIN_CLEARNESS + ENOUGH_LINES.saturating_sub(lines) as f32 * EACH_LINE_LESS
}

/// The lines at `speed` that some shift brings into the sound.
fn within_reach(lines: &[Span], speed: f64, heard: &Heard) -> Vec<Span> {
    let at_speed = lines.iter().map(|line| line.at_speed(speed));
    at_speed
        .filter(|line| {
            line.end_ms.saturating_add(MAX_SHIFT_MS) > heard.start_ms
                && line.start_ms.saturating_sub(MAX_SHIFT_MS) < heard.end_ms()
        })
        .collect()
}

#[cfg(test)]
#[path = "verdict_tests.rs"]
mod tests;
