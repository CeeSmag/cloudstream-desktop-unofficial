//! When a challenge has had long enough to pass by itself and needs the viewer.

use std::time::{Duration, Instant};

use crate::verification::DocumentId;

/// How long a challenge may take to pass by itself before the app hears that it needs the viewer.
const INTERACTION_GRACE: Duration = Duration::from_secs(4);

/// The challenge page being waited for, and whether the app has heard about it.
#[derive(Default)]
pub(crate) struct InputGrace {
    since: Option<(DocumentId, Instant)>,
    notified: Option<DocumentId>,
}

impl InputGrace {
    pub(crate) fn observe(&mut self, document: Option<DocumentId>, now: Instant) {
        let Some(document) = document else {
            self.since = None;
            return;
        };
        if self.since.map(|(id, _)| id) != Some(document) {
            self.since = Some((document, now));
        }
    }

    pub(crate) fn clear(&mut self) {
        self.since = None;
        self.notified = None;
    }

    pub(crate) fn take_due(&mut self, active: Option<DocumentId>, now: Instant) -> bool {
        let Some((document, since)) = self.since else {
            return false;
        };
        if self.notified == Some(document)
            || active != Some(document)
            || now.saturating_duration_since(since) < INTERACTION_GRACE
        {
            return false;
        }
        self.notified = Some(document);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn input_grace_fires_once_after_grace_for_the_active_challenge_only() {
        let mut grace = InputGrace::default();
        let t0 = Instant::now();
        let doc1 = DocumentId(1);
        let doc2 = DocumentId(2);
        assert!(!grace.take_due(Some(doc1), t0));
        grace.observe(Some(doc1), t0);
        // Before grace period elapses: silent.
        assert!(!grace.take_due(
            Some(doc1),
            t0 + INTERACTION_GRACE - Duration::from_millis(1)
        ));
        // If active document changed: does not fire for stale doc.
        assert!(!grace.take_due(Some(doc2), t0 + INTERACTION_GRACE));
        // At exact grace boundary while active: fires once.
        assert!(grace.take_due(Some(doc1), t0 + INTERACTION_GRACE));
        assert!(!grace.take_due(Some(doc1), t0 + INTERACTION_GRACE + Duration::from_secs(1)));
        // Re-observing the same doc does not reset the timestamp or re-arm.
        grace.observe(Some(doc1), t0 + Duration::from_secs(10));
        assert!(!grace.take_due(Some(doc1), t0 + Duration::from_secs(20)));
        // A new challenge document gets its own grace window.
        grace.observe(Some(doc2), t0 + Duration::from_secs(10));
        assert!(grace.take_due(Some(doc2), t0 + Duration::from_secs(10) + INTERACTION_GRACE));
        // Clear resets both timer and notified marker.
        grace.clear();
        grace.observe(Some(doc2), t0 + Duration::from_secs(20));
        assert!(grace.take_due(Some(doc2), t0 + Duration::from_secs(20) + INTERACTION_GRACE));
    }
}
