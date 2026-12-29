//! Asks groups of lines one by one where they fit best near the shift found for all of them.
//!
//! The right shift is right for every part of the sound. A chance hit is carried by a few lines, a
//! file at another speed is later and later (or earlier) from group to group, and a file made for
//! another cut of the film jumps in between: in each case the groups do not agree.

use crate::evidence::Evidence;
use crate::heard::STEP_MS;
use crate::lines::Span;
use crate::search::highest;

/// Lines asked together; fewer say little on their own.
const LINES_PER_GROUP: usize = 6;
/// How far around the common shift a group may look for its own.
const LOOK_AROUND_MS: i64 = 2_000;
/// Groups this near the common shift agree with it.
const AGREE_MS: i64 = 250;

/// Where one group of lines fits best.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Group {
    /// Its own best shift, less the common one.
    pub(crate) off_ms: i64,
}

/// The groups of `lines` (those with sound, in time order) around `shift_ms`.
pub(crate) fn groups(evidence: &Evidence, lines: &[Span], shift_ms: i64) -> Vec<Group> {
    let size = LINES_PER_GROUP.max(lines.len().div_ceil(MAX_GROUPS));
    lines
        .chunks(size)
        .filter(|lines| lines.len() >= LINES_PER_GROUP)
        .filter_map(|lines| {
            let steps = LOOK_AROUND_MS / STEP_MS;
            let fits = (-steps..=steps).map(|step| {
                let fit = evidence.fit(lines, shift_ms + step * STEP_MS);
                fit.talk + fit.starts
            });
            let (best, _) = highest(fits.enumerate())?;
            Some(Group {
                off_ms: (best as i64 - steps) * STEP_MS,
            })
        })
        .collect()
}

/// More groups than this do not tell more; they grow instead.
const MAX_GROUPS: usize = 12;

/// The share of groups that agree with the common shift.
pub(crate) fn agreement(groups: &[Group]) -> f32 {
    let agreeing = groups.iter().filter(|g| g.off_ms.abs() <= AGREE_MS).count();
    agreeing as f32 / groups.len().max(1) as f32
}
