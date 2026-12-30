//! How long one site's check took and what it asked of the viewer, for one log line per check.

use std::time::{Duration, Instant};

/// The course of one check.
#[derive(Debug, Clone, Copy)]
pub(crate) struct CheckTimes {
    asked: Instant,
    shown_after: Option<Duration>,
    /// How often it was the viewer's turn: 0 when the site let the browser in at once, 2 and more
    /// when it asked again after an answer.
    pub(crate) calls: u32,
    /// Buttons the viewer pressed in the app for this check. Ticks on the site's page are not seen
    /// here; the helper logs them.
    pub(crate) app_buttons: u32,
}

impl CheckTimes {
    pub(crate) fn starting(asked: Instant) -> Self {
        Self {
            asked,
            shown_after: None,
            calls: 0,
            app_buttons: 0,
        }
    }

    /// The check came on screen; only the first time counts.
    pub(crate) fn shown(&mut self, now: Instant) {
        let after = now.saturating_duration_since(self.asked);
        self.shown_after.get_or_insert(after);
    }

    /// Writes the check's line. The host is the only thing it says about the site. `reason` is why a
    /// check failed.
    pub(crate) fn log(&self, host: &str, outcome: &str, reason: Option<&str>, now: Instant) {
        let total = now.saturating_duration_since(self.asked);
        tracing::info!(
            host,
            outcome,
            reason,
            total_ms = total.as_millis(),
            shown_ms = ?self.shown_after.map(|after| after.as_millis()),
            calls = self.calls,
            app_buttons = self.app_buttons,
            "site check finished"
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_time_on_screen_counts() {
        let start = Instant::now();
        let mut times = CheckTimes::starting(start);
        assert_eq!(times.shown_after, None);
        times.shown(start + Duration::from_millis(300));
        times.shown(start + Duration::from_secs(9));
        assert_eq!(times.shown_after, Some(Duration::from_millis(300)));
    }

    #[test]
    fn the_line_says_how_the_check_went() {
        let start = Instant::now();
        let mut times = CheckTimes::starting(start);
        times.shown(start + Duration::from_millis(250));
        times.calls = 2;
        let ((), log) = log_capture::captured(|| {
            times.log(
                "site.test",
                "passed",
                None,
                start + Duration::from_millis(2_600),
            );
        });
        assert!(!log.text.contains("reason"), "{}", log.text);
        for part in [
            "site.test",
            "passed",
            "total_ms=2600",
            "Some(250)",
            "calls=2",
            "app_buttons=0",
        ] {
            assert!(log.text.contains(part), "{part} in {}", log.text);
        }
    }

    #[test]
    fn a_failed_check_says_why() {
        let start = Instant::now();
        let ((), log) = log_capture::captured(|| {
            CheckTimes::starting(start).log("site.test", "failed", Some("no box came"), start);
        });
        assert!(log.text.contains(r#"reason="no box came""#), "{}", log.text);
    }
}
