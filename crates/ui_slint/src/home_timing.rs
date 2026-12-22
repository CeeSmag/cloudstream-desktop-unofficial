//! How long the viewer waits for Home after starting the app: one log line per launch for the
//! saved Home, one for the first fresh rows and one for the whole fresh Home (docs/MEMORY.md compares them between versions).

use std::time::{Duration, Instant};

/// Where the shelves on screen came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum HomeSource {
    /// The last session's Home, read from disk.
    Saved,
    /// The first rows of the provider's answer (only without a saved Home).
    FirstRows,
    /// The provider's whole answer.
    Fresh,
}

impl HomeSource {
    fn label(self) -> &'static str {
        match self {
            Self::Saved => "saved",
            Self::FirstRows => "first rows",
            Self::Fresh => "fresh",
        }
    }
}

/// Remembers which arrivals of this launch were already reported.
#[derive(Debug, Default)]
pub(crate) struct HomeTiming {
    saved_reported: bool,
    first_rows_reported: bool,
    fresh_reported: bool,
}

impl HomeTiming {
    /// The time since `launched` the first time `source` shows shelves; `None` afterwards.
    fn first_arrival(
        &mut self,
        source: HomeSource,
        launched: Instant,
        now: Instant,
    ) -> Option<Duration> {
        let reported = match source {
            HomeSource::Saved => &mut self.saved_reported,
            HomeSource::FirstRows => &mut self.first_rows_reported,
            HomeSource::Fresh => &mut self.fresh_reported,
        };
        if std::mem::replace(reported, true) {
            return None;
        }
        Some(now.saturating_duration_since(launched))
    }

    /// Logs the first arrival of `source` in this launch. `launched` is `None` in tests.
    pub(crate) fn report(&mut self, source: HomeSource, launched: Option<Instant>, shelves: usize) {
        let Some(launched) = launched else {
            return;
        };
        if let Some(waited) = self.first_arrival(source, launched, Instant::now()) {
            tracing::info!(
                source = source.label(),
                since_launch_ms = waited.as_millis(),
                shelves,
                "Home shown"
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn first_arrival_reports_each_source_once_per_launch() {
        let launched = Instant::now();
        let mut timing = HomeTiming::default();
        let after = |ms| launched + Duration::from_millis(ms);
        assert_eq!(
            timing.first_arrival(HomeSource::Saved, launched, after(300)),
            Some(Duration::from_millis(300))
        );
        assert_eq!(
            timing.first_arrival(HomeSource::Fresh, launched, after(5_000)),
            Some(Duration::from_secs(5))
        );
        assert_eq!(
            timing.first_arrival(HomeSource::Saved, launched, after(6_000)),
            None
        );
        assert_eq!(
            timing.first_arrival(HomeSource::Fresh, launched, after(7_000)),
            None
        );
    }
}
