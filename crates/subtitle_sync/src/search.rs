//! Tries every shift and says how far the best one stands out from the rest.

use crate::evidence::Evidence;
use crate::heard::STEP_MS;
use crate::lines::Span;

/// The largest shift tried, either way.
pub(crate) const MAX_SHIFT_MS: i64 = 90_000;
/// Shifts this near the best one belong to its own peak.
const PEAK_REACH: usize = 1_500 / STEP_MS as usize;
/// Turns the median distance from the median into a standard deviation.
const MEDIAN_TO_DEVIATION: f32 = 1.4826;

/// The best shift and how sure it is.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Peak {
    pub(crate) shift_ms: i64,
    /// How many deviations the best shift stands above the middle of all shifts.
    pub(crate) height: f32,
    /// How many deviations it stands above the best shift elsewhere.
    pub(crate) lead: f32,
}

/// The fit for every shift from `-MAX_SHIFT_MS` to `MAX_SHIFT_MS`, in steps of `STEP_MS`.
pub(crate) fn curve(evidence: &Evidence, lines: &[Span]) -> Vec<f32> {
    let steps = MAX_SHIFT_MS / STEP_MS;
    let fits: Vec<_> = (-steps..=steps)
        .map(|step| evidence.fit(lines, step * STEP_MS))
        .collect();
    let talk = in_deviations(&fits.iter().map(|fit| fit.talk).collect::<Vec<_>>());
    let starts = in_deviations(&fits.iter().map(|fit| fit.starts).collect::<Vec<_>>());
    talk.iter().zip(&starts).map(|(t, s)| t + s).collect()
}

/// The highest point of a curve.
pub(crate) fn peak(curve: &[f32]) -> Option<Peak> {
    let (at, top) = highest(curve.iter().copied().enumerate())?;
    let away = |(place, _): &(usize, f32)| place.abs_diff(at) > PEAK_REACH;
    let others: Vec<f32> = curve
        .iter()
        .copied()
        .enumerate()
        .filter(away)
        .map(|(_, value)| value)
        .collect();
    let (middle, deviation) = middle_and_deviation(&others)?;
    let next = others.iter().copied().fold(f32::MIN, f32::max);
    Some(Peak {
        shift_ms: at as i64 * STEP_MS - MAX_SHIFT_MS / STEP_MS * STEP_MS,
        height: (top - middle) / deviation,
        lead: (top - next) / deviation,
    })
}

pub(crate) fn highest(values: impl Iterator<Item = (usize, f32)>) -> Option<(usize, f32)> {
    values.max_by(|a, b| a.1.total_cmp(&b.1))
}

fn in_deviations(values: &[f32]) -> Vec<f32> {
    let (middle, deviation) = middle_and_deviation(values).unwrap_or((0.0, 1.0));
    values.iter().map(|v| (v - middle) / deviation).collect()
}

/// The median and the deviation told by the median distance from it: a few high peaks, the right
/// shift among them, do not change either.
fn middle_and_deviation(values: &[f32]) -> Option<(f32, f32)> {
    let middle = median(values.to_vec())?;
    let distances = values.iter().map(|v| (v - middle).abs()).collect();
    let deviation = median(distances)? * MEDIAN_TO_DEVIATION;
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
