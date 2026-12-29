//! Tries every shift and says how far the best one stands out from the rest.

use crate::evidence::{Evidence, Fit};
use crate::heard::STEP_MS;
use crate::lines::Span;

/// The largest shift tried, either way.
pub(crate) const MAX_SHIFT_MS: i64 = 90_000;
/// Shifts this near the best one belong to its own peak.
const PEAK_REACH: usize = 1_500 / STEP_MS as usize;
/// Turns the median distance from the median into a standard deviation.
const MEDIAN_TO_DEVIATION: f32 = 1.4826;

/// A shift that brings fewer lines to where people talk than this share of the most is left out: with
/// hardly a line the fit is near nothing, and among many such shifts every chance hit stands out.
const ENOUGH_LINES: f32 = 0.25;
/// With fewer shifts left than this share, there is too little to stand out from.
const ENOUGH_SHIFTS: f32 = 0.4;

/// How well the lines fit at the shifts that can be compared, by the place of the shift.
type Curve = Vec<(usize, f32)>;

/// The best shift and how sure it is.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Peak {
    pub(crate) shift_ms: i64,
    /// How many deviations the best shift stands above the middle of all shifts.
    pub(crate) height: f32,
    /// How many deviations it stands above the best shift elsewhere.
    pub(crate) lead: f32,
}

/// The fit for the shifts from `-MAX_SHIFT_MS` to `MAX_SHIFT_MS`, in steps of `STEP_MS`, that can be
/// compared. Empty when there are too few.
pub(crate) fn curve(evidence: &Evidence, lines: &[Span]) -> Curve {
    let fits = every_fit(evidence, lines);
    let all = fits.len();
    let most = fits.iter().map(|(_, fit)| fit.lines).max().unwrap_or(0);
    let is_enough = |fit: &Fit| fit.lines > 0 && fit.lines as f32 >= most as f32 * ENOUGH_LINES;
    let compared: Vec<_> = fits.into_iter().filter(|(_, fit)| is_enough(fit)).collect();
    if (compared.len() as f32) < all as f32 * ENOUGH_SHIFTS {
        return Curve::new();
    }
    together(&compared)
}

/// The shift that fits best, however little it stands out. Every shift counts: in a short piece the
/// lines per shift differ widely, and the right one may have few.
pub(crate) fn best_shift(evidence: &Evidence, lines: &[Span]) -> Option<i64> {
    let curve = together(&every_fit(evidence, lines));
    highest(curve.into_iter()).map(|(place, _)| shift_at(place))
}

fn every_fit(evidence: &Evidence, lines: &[Span]) -> Vec<(usize, Fit)> {
    let steps = 0..=(2 * MAX_SHIFT_MS / STEP_MS) as usize;
    steps
        .map(|place| (place, evidence.fit(lines, shift_at(place))))
        .collect()
}

fn shift_at(place: usize) -> i64 {
    place as i64 * STEP_MS - MAX_SHIFT_MS / STEP_MS * STEP_MS
}

/// Both answers of each fit in one number.
fn together(fits: &[(usize, Fit)]) -> Curve {
    let talk = in_deviations(fits.iter().map(|(_, fit)| fit.talk));
    let starts = in_deviations(fits.iter().map(|(_, fit)| fit.starts));
    let places = fits.iter().map(|(place, _)| *place);
    places
        .zip(talk.iter().zip(&starts).map(|(t, s)| t + s))
        .collect()
}

/// The highest point of a curve.
pub(crate) fn peak(curve: &[(usize, f32)]) -> Option<Peak> {
    let (at, top) = highest(curve.iter().copied())?;
    let away = |(place, _): &(usize, f32)| place.abs_diff(at) > PEAK_REACH;
    let others: Vec<f32> = curve
        .iter()
        .copied()
        .filter(away)
        .map(|(_, value)| value)
        .collect();
    let (middle, deviation) = middle_and_deviation(&others)?;
    let next = others.iter().copied().fold(f32::MIN, f32::max);
    Some(Peak {
        shift_ms: shift_at(at),
        height: (top - middle) / deviation,
        lead: (top - next) / deviation,
    })
}

pub(crate) fn highest(values: impl Iterator<Item = (usize, f32)>) -> Option<(usize, f32)> {
    values.max_by(|a, b| a.1.total_cmp(&b.1))
}

fn in_deviations(values: impl Iterator<Item = f32>) -> Vec<f32> {
    let values: Vec<f32> = values.collect();
    let (middle, deviation) = middle_and_deviation(&values).unwrap_or((0.0, 1.0));
    values.iter().map(|v| (v - middle) / deviation).collect()
}

/// The median and the deviation from it. The deviation told by the median distance is not changed by
/// a few high peaks, the right shift among them; the usual one is larger where most values lie
/// close together and some far away. The larger one counts, so that nothing stands out too easily.
fn middle_and_deviation(values: &[f32]) -> Option<(f32, f32)> {
    let middle = median(values.to_vec())?;
    let distances = values.iter().map(|v| (v - middle).abs()).collect();
    let squares = values.iter().map(|v| (v - middle).powi(2)).sum::<f32>();
    let usual = (squares / values.len() as f32).sqrt();
    let deviation = usual.max(median(distances)? * MEDIAN_TO_DEVIATION);
    (deviation > f32::EPSILON).then_some((middle, deviation))
}

fn median(mut values: Vec<f32>) -> Option<f32> {
    let half = values.len() / 2;
    if values.is_empty() {
        return None;
    }
    let (_, middle, _) = values.select_nth_unstable_by(half, f32::total_cmp);
    Some(*middle)
}
