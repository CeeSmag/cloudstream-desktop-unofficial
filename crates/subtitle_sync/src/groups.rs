//! Asks groups of lines one by one whether they fit clearly better near the shift found for all.
//!
//! The right shift is right for every part of the sound. A chance hit is carried by a few lines, a
//! file at another speed is later and later (or earlier) from group to group, and a file made for
//! another cut of the film jumps in between: in each case some groups speak against it. A group
//! whose lines nobody hears well fits a little everywhere and speaks neither for nor against.

use crate::evidence::Evidence;
use crate::heard::STEP_MS;
use crate::lines::Span;

/// Lines asked together; fewer say little on their own.
const LINES_PER_GROUP: usize = 6;
/// How far around the common shift a group may look for its own.
const LOOK_AROUND_MS: i64 = 2_000;
/// This near the common shift is the same shift.
const SAME_MS: i64 = 250;
/// A group that fits better elsewhere by more than this, in units of chance, speaks against.
const CLEARLY_BETTER: f32 = 2.0;
/// More groups than this do not tell more; they grow instead.
const MAX_GROUPS: usize = 12;

/// The share of groups of `lines` (those with sound, in time order) that have nothing against
/// `shift_ms`; 0 when there are too few lines for a group.
pub(crate) fn agreement(evidence: &Evidence, lines: &[Span], shift_ms: i64) -> f32 {
    let size = LINES_PER_GROUP.max(lines.len().div_ceil(MAX_GROUPS));
    let groups = lines.chunks(size).filter(|g| g.len() >= LINES_PER_GROUP);
    let (mut asked, mut agreeing) = (0, 0);
    for group in groups {
        asked += 1;
        agreeing += usize::from(has_nothing_against(evidence, group, shift_ms));
    }
    agreeing as f32 / asked.max(1) as f32
}

fn has_nothing_against(evidence: &Evidence, group: &[Span], shift_ms: i64) -> bool {
    let steps = LOOK_AROUND_MS / STEP_MS;
    let (mut anywhere, mut here) = (f32::MIN, f32::MIN);
    for off_ms in (-steps..=steps).map(|step| step * STEP_MS) {
        let fit = evidence.fit(group, shift_ms + off_ms);
        let fit = fit.talk + fit.starts;
        anywhere = anywhere.max(fit);
        if off_ms.abs() <= SAME_MS {
            here = here.max(fit);
        }
    }
    anywhere - here <= CLEARLY_BETTER
}
