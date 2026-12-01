//! Where a source that can't skip ahead starts, and which jumps it allows.
//!
//! Its host sends the video only from the start, so reaching a point means reading everything
//! before it. A few minutes are worth the wait (catching up); further than that the viewer starts
//! over instead of watching a long buffering spinner. Jumps stay inside what is downloaded.
//!
//! The official app always starts such a source at 0 and refuses every jump; catching up and
//! jumping inside the downloaded part are deliberate deviations (the owner's choice).

use app_services::SeekSupport;
use player_api::{Seeking, TimeRange};

/// How far into a video a source that can't skip ahead still catches up to the viewer's spot.
/// Five minutes of a large file read at a typical 30 MB/s is a wait of about half a minute;
/// further than that, starting over is kinder than a long spinner (owner's choice).
pub(crate) const CATCH_UP_LIMIT_MS: i64 = 5 * 60_000;

/// Where a source starts, given whether it can skip ahead and where the viewer wants to be.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum StartPlan {
    /// A seekable source: start at the wanted point.
    At(i64),
    /// Can't skip ahead, but the wanted point is close: read up to it.
    CatchUp(i64),
    /// Can't skip ahead and the viewer wants the start anyway.
    FromStart,
    /// Can't skip ahead and the wanted point is too far: start from the beginning.
    StartOver,
}

impl StartPlan {
    /// The position the player opens the stream at.
    pub(crate) fn start_ms(self) -> i64 {
        match self {
            Self::At(ms) | Self::CatchUp(ms) => ms,
            Self::FromStart | Self::StartOver => 0,
        }
    }

    /// How far the player may jump when it opens the stream: catching up needs mpv to read to the
    /// start point; from the beginning it stays inside what is downloaded.
    pub(crate) fn seeking(self) -> Seeking {
        match self {
            Self::At(_) | Self::CatchUp(_) => Seeking::Anywhere,
            Self::FromStart | Self::StartOver => Seeking::WithinDownloaded,
        }
    }
}

/// Where a source with `seek` support starts when the viewer wants to be at `wanted_ms`.
pub(crate) fn start_plan(seek: SeekSupport, wanted_ms: i64) -> StartPlan {
    let wanted_ms = wanted_ms.max(0);
    match seek {
        SeekSupport::Seekable => StartPlan::At(wanted_ms),
        SeekSupport::FromStartOnly if wanted_ms == 0 => StartPlan::FromStart,
        SeekSupport::FromStartOnly if wanted_ms <= CATCH_UP_LIMIT_MS => {
            StartPlan::CatchUp(wanted_ms)
        }
        SeekSupport::FromStartOnly => StartPlan::StartOver,
    }
}

/// Whether picking a source with `seek` support at `position_ms` must first ask the viewer to start
/// over (the owner's rule: ask, never silently lose the place).
pub(crate) fn needs_start_over_confirm(seek: SeekSupport, position_ms: i64) -> bool {
    start_plan(seek, position_ms) == StartPlan::StartOver
}

/// Whether a jump to `target_ms` may be sent: always on a seekable source, and inside what is
/// downloaded on one that can't skip ahead.
pub(crate) fn seek_allowed(seek: SeekSupport, target_ms: i64, downloaded: &[TimeRange]) -> bool {
    seek.is_seekable() || downloaded.iter().any(|range| range.contains(target_ms))
}

#[cfg(test)]
mod tests {
    use super::*;

    const THREE_TWENTY: i64 = 200_000;
    const EIGHT_NINE: i64 = 489_200;

    #[test]
    fn start_plan_a_seekable_source_starts_where_the_viewer_was() {
        assert_eq!(
            start_plan(SeekSupport::Seekable, EIGHT_NINE),
            StartPlan::At(EIGHT_NINE)
        );
        assert_eq!(start_plan(SeekSupport::Seekable, 0), StartPlan::At(0));
        assert_eq!(StartPlan::At(EIGHT_NINE).seeking(), Seeking::Anywhere);
    }

    #[test]
    fn start_plan_a_source_that_cant_skip_ahead_catches_up_within_five_minutes() {
        let plan = start_plan(SeekSupport::FromStartOnly, THREE_TWENTY);
        assert_eq!(plan, StartPlan::CatchUp(THREE_TWENTY));
        assert_eq!(plan.start_ms(), THREE_TWENTY);
        assert_eq!(plan.seeking(), Seeking::Anywhere, "mpv must read up to it");
        assert_eq!(
            start_plan(SeekSupport::FromStartOnly, CATCH_UP_LIMIT_MS),
            StartPlan::CatchUp(CATCH_UP_LIMIT_MS),
            "exactly five minutes still catches up"
        );
    }

    #[test]
    fn start_plan_a_source_that_cant_skip_ahead_starts_over_past_five_minutes() {
        let plan = start_plan(SeekSupport::FromStartOnly, CATCH_UP_LIMIT_MS + 1);
        assert_eq!(plan, StartPlan::StartOver);
        assert_eq!(plan.start_ms(), 0);
        assert_eq!(plan.seeking(), Seeking::WithinDownloaded);
        assert_eq!(
            start_plan(SeekSupport::FromStartOnly, EIGHT_NINE),
            StartPlan::StartOver
        );
    }

    #[test]
    fn start_plan_from_the_beginning_stays_within_what_is_downloaded() {
        let plan = start_plan(SeekSupport::FromStartOnly, 0);
        assert_eq!(plan, StartPlan::FromStart);
        assert_eq!(plan.seeking(), Seeking::WithinDownloaded);
        assert_eq!(
            start_plan(SeekSupport::FromStartOnly, -5),
            StartPlan::FromStart
        );
    }

    #[test]
    fn needs_start_over_confirm_only_past_five_minutes_on_a_source_that_cant_skip_ahead() {
        assert!(needs_start_over_confirm(
            SeekSupport::FromStartOnly,
            EIGHT_NINE
        ));
        assert!(!needs_start_over_confirm(
            SeekSupport::FromStartOnly,
            THREE_TWENTY
        ));
        assert!(!needs_start_over_confirm(SeekSupport::Seekable, EIGHT_NINE));
    }

    #[test]
    fn seek_allowed_inside_what_is_downloaded_only_when_the_source_cant_skip_ahead() {
        let downloaded = [TimeRange {
            start_ms: 0,
            end_ms: 90_000,
        }];
        assert!(seek_allowed(
            SeekSupport::FromStartOnly,
            60_000,
            &downloaded
        ));
        assert!(!seek_allowed(
            SeekSupport::FromStartOnly,
            600_000,
            &downloaded
        ));
        assert!(!seek_allowed(SeekSupport::FromStartOnly, 10, &[]));
        assert!(seek_allowed(SeekSupport::Seekable, 600_000, &[]));
    }
}
