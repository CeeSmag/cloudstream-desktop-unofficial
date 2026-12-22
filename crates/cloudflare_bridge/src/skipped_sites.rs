//! Sites whose check just failed or was skipped by the viewer. They are left alone for a while, so
//! a plugin that keeps asking cannot put the same check back on screen again and again.

use std::collections::HashMap;
use std::time::{Duration, Instant};

/// How long a site is left alone.
pub(crate) const SKIP_TIME: Duration = Duration::from_secs(5 * 60);
/// Most sites remembered; the ones closest to their end are forgotten first.
const MAX_SITES: usize = 128;

/// The sites left alone, by origin.
#[derive(Debug, Default)]
pub(crate) struct SkippedSites {
    until: HashMap<String, Instant>,
}

impl SkippedSites {
    /// Leaves `origin` alone from `now` on.
    pub(crate) fn skip(&mut self, origin: &str, now: Instant) {
        self.until.retain(|_, until| now < *until);
        if self.until.len() >= MAX_SITES {
            let first = self.until.iter().min_by_key(|(_, until)| **until);
            if let Some(origin) = first.map(|(origin, _)| origin.clone()) {
                self.until.remove(&origin);
            }
        }
        self.until.insert(origin.to_owned(), now + SKIP_TIME);
    }

    /// True while `origin` is left alone.
    pub(crate) fn is_skipped(&self, origin: &str, now: Instant) -> bool {
        self.until.get(origin).is_some_and(|until| now < *until)
    }

    /// `origin` may be checked again: it passed, or the viewer asked for it.
    pub(crate) fn forget(&mut self, origin: &str) {
        self.until.remove(origin);
    }

    /// Every site may be checked again.
    pub(crate) fn clear(&mut self) {
        self.until.clear();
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
    fn only_so_many_sites_are_remembered() {
        let (mut sites, now) = (SkippedSites::default(), Instant::now());
        for index in 0..=MAX_SITES {
            let at = now + Duration::from_millis(u64::try_from(index).expect("small"));
            sites.skip(&format!("site{index}"), at);
        }
        assert_eq!(sites.until.len(), MAX_SITES);
        assert!(!sites.is_skipped("site0", now), "the oldest goes first");
        assert!(sites.is_skipped(&format!("site{MAX_SITES}"), now));
    }
}
