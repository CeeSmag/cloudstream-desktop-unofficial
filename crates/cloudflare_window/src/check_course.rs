//! Whether a check needs the viewer yet. Its first pages run out of their sight: in every visit of two
//! viewer's tests they went on by themselves for about ten seconds, and many checks end there. From the
//! moment it needs them on, all its pages are for the viewer.

use std::fmt;
use std::time::{Duration, Instant};

/// How many checks run out of sight at once. One card can only be answered after the other, so more than
/// the next site has nothing to gain, and each costs processor time (`docs/MEMORY.md`, H17).
pub(crate) const MAX_UNSEEN: usize = 2;

/// How long a page may be there without going on. In the tests the pages that went on by themselves did
/// so after at most 7.6 s. One that stays has its box on show, as a rule.
const PAGE_TIME: Duration = Duration::from_secs(8);

/// How long a check may go on unseen in all, whatever its pages do. One that loads itself anew for ever,
/// or whose site does not answer, must not keep the others from their turn.
const UNSEEN_TIME: Duration = Duration::from_secs(30);

/// Why a check needs the viewer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Call {
    /// The site was sent the pass its own page brought, and asks once more: now comes the box.
    PassNotEnough,
    PageStays,
    TakesLong,
    ViewerAsked,
}

impl fmt::Display for Call {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::PassNotEnough => "the site asks once more after a new pass",
            Self::PageStays => "its page does not go on by itself",
            Self::TakesLong => "it does not come to an end by itself",
            Self::ViewerAsked => "the viewer wants to see it",
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CheckCourse {
    /// None of its pages has run yet.
    Waiting,
    /// Its pages run where the viewer does not see them.
    Unseen { since: Instant },
    /// It needs the viewer, or cannot run without being seen.
    ForViewer,
}

impl CheckCourse {
    pub(crate) fn is_for_viewer(self) -> bool {
        self == Self::ForViewer
    }

    pub(crate) fn runs_unseen(self) -> bool {
        matches!(self, Self::Unseen { .. })
    }

    /// Why the check cannot go on unseen, if it cannot; `page_since` is when the page started that runs
    /// now, None between two pages.
    pub(crate) fn call(self, page_since: Option<Instant>, now: Instant) -> Option<Call> {
        let Self::Unseen { since } = self else {
            return None;
        };
        let lasts = |since: Instant, time: Duration| now.saturating_duration_since(since) >= time;
        if page_since.is_some_and(|since| lasts(since, PAGE_TIME)) {
            return Some(Call::PageStays);
        }
        lasts(since, UNSEEN_TIME).then_some(Call::TakesLong)
    }
}

/// The checks whose turn it is to run unseen: the oldest of those that wait, as many as there is room
/// for beside the `running` ones.
pub(crate) fn next_unseen(mut waiting: Vec<(Instant, String)>, running: usize) -> Vec<String> {
    waiting.sort();
    let room = MAX_UNSEEN.saturating_sub(running);
    waiting.truncate(room);
    waiting.into_iter().map(|(_, key)| key).collect()
}

#[cfg(test)]
#[path = "check_course_tests.rs"]
mod tests;
