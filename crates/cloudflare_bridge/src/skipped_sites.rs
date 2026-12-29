//! Sites whose check just failed or was skipped by the viewer. They are left alone for a while, so
//! a plugin that keeps asking cannot put the same check back on screen again and again.

use std::collections::HashMap;
use std::time::{Duration, Instant};

/// How long a site is left alone.
pub(crate) const SKIP_TIME: Duration = Duration::from_secs(5 * 60);
/// The same for a site that took none of the viewer's answers: a new check would only go the same
/// way. About as long as a pass lasts, so that nobody is asked more often than on a site that works.
pub(crate) const REFUSED_TIME: Duration = Duration::from_secs(30 * 60);
/// Why the helper gave up on such a site. The viewer reads it after the site's name.
pub const CHECK_REFUSED: &str =
    "it does not accept the check in this app. It is left out for 30 minutes";
/// Why the helper gave up on a check whose page showed neither its box nor an answer.
pub const CHECK_STOOD_STILL: &str =
    "its check did not get any further, also after it was loaded again";
/// Most sites remembered; the ones closest to their end are forgotten first.
const MAX_SITES: usize = 128;

/// Why a site is left alone, and until when.
#[derive(Debug, Clone, Copy)]
struct Rest {
    until: Instant,
    refuses: bool,
}

/// The sites left alone, by origin.
#[derive(Debug, Default)]
pub(crate) struct SkippedSites {
    resting: HashMap<String, Rest>,
}

impl SkippedSites {
    /// Leaves `origin` alone from `now` on.
    pub(crate) fn skip(&mut self, origin: &str, now: Instant) {
        self.rest(origin, now, now + SKIP_TIME, false);
    }

    /// The same for an `origin` that does not accept the check.
    pub(crate) fn refuse(&mut self, origin: &str, now: Instant) {
        self.rest(origin, now, now + REFUSED_TIME, true);
    }

    fn rest(&mut self, origin: &str, now: Instant, until: Instant, refuses: bool) {
        self.resting.retain(|_, rest| now < rest.until);
        if self.resting.len() >= MAX_SITES {
            let first = self.resting.iter().min_by_key(|(_, rest)| rest.until);
            if let Some(origin) = first.map(|(origin, _)| origin.clone()) {
                self.resting.remove(&origin);
            }
        }
        let rest = Rest { until, refuses };
        self.resting.insert(origin.to_owned(), rest);
    }

    /// How long `origin` is still left alone.
    pub(crate) fn time_left(&self, origin: &str, now: Instant) -> Option<Duration> {
        let rest = self.resting.get(origin)?;
        rest.until.checked_duration_since(now)
    }

    /// True while `origin` is left alone.
    pub(crate) fn is_skipped(&self, origin: &str, now: Instant) -> bool {
        self.resting
            .get(origin)
            .is_some_and(|rest| now < rest.until)
    }

    /// `origin` may be checked again: it passed, or the viewer asked for it.
    pub(crate) fn forget(&mut self, origin: &str) {
        self.resting.remove(origin);
    }

    /// The viewer wants every site tried again. One that refuses the check would only ask them for
    /// the same in vain, so it stays out.
    pub(crate) fn clear(&mut self) {
        self.resting.retain(|_, rest| rest.refuses);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_skipped_site_is_left_alone_for_a_while() {
        let (mut sites, now) = (SkippedSites::default(), Instant::now());
        assert!(!sites.is_skipped("a", now));
        sites.skip("a", now);
        assert!(sites.is_skipped("a", now + SKIP_TIME - Duration::from_millis(1)));
        assert!(!sites.is_skipped("a", now + SKIP_TIME));
        assert!(!sites.is_skipped("b", now));
    }

    #[test]
    fn a_site_is_checked_again_once_it_is_forgotten() {
        let (mut sites, now) = (SkippedSites::default(), Instant::now());
        for origin in ["a", "b", "c"] {
            sites.skip(origin, now);
        }
        sites.forget("a");
        assert!(!sites.is_skipped("a", now));
        assert!(sites.is_skipped("b", now));
        sites.clear();
        assert!(!sites.is_skipped("c", now));
    }

    #[test]
    fn a_site_that_refuses_the_check_stays_out_for_longer() {
        let (mut sites, now) = (SkippedSites::default(), Instant::now());
        sites.refuse("a", now);
        sites.clear();
        assert!(sites.is_skipped("a", now + REFUSED_TIME - Duration::from_millis(1)));
        assert!(!sites.is_skipped("a", now + REFUSED_TIME));
        sites.forget("a");
        assert!(!sites.is_skipped("a", now), "it passed after all");
        assert!(CHECK_REFUSED.contains(&format!("{} minutes", REFUSED_TIME.as_secs() / 60)));
    }

    #[test]
    fn only_so_many_sites_are_remembered() {
        let (mut sites, now) = (SkippedSites::default(), Instant::now());
        for index in 0..=MAX_SITES {
            let at = now + Duration::from_millis(u64::try_from(index).expect("small"));
            sites.skip(&format!("site{index}"), at);
        }
        assert_eq!(sites.resting.len(), MAX_SITES);
        assert!(!sites.is_skipped("site0", now), "the oldest goes first");
        assert!(sites.is_skipped(&format!("site{MAX_SITES}"), now));
    }
}
