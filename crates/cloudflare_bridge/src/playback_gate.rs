//! Pure decisions for Playback Quiet Mode and helper parking during Layer 4 video playback.
//!
//! Kept free of threads, files, and helper processes so every branch is deterministically
//! verifiable in T1 unit tests.

/// Retryable (non-remembered) reason returned to the sidecar when a background Cloudflare check
/// is paused while video is actively playing. Because it uses `Outcome::Waiting` (`retry=true`),
/// the sidecar does not cache the host as declined for 5 minutes.
pub const PLAYBACK_QUIET_REASON: &str = "paused during video playback";

/// Decision for a newly arrived Cloudflare verification request that had no saved pass.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum IncomingVerifyDecision {
    /// Route normally (launch helper for allowed hosts or prompt the viewer).
    RouteNormally,
    /// Answer immediately with a retryable quiet deferral without launching a browser or banner.
    DeferQuiet,
}

/// Decision for a newly arrived hidden `WebViewResolver` request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum IncomingResolveDecision {
    /// Forward to the verification helper as usual.
    RunInHelper,
    /// Finish immediately with an empty `Done` outcome (no browser launched, no error banner).
    FinishEmpty,
}

/// Decision for an in-flight verification request when Playback Quiet Mode is entered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum InFlightVerifyDecision {
    /// Leave the request untouched (viewer is interacting with or requested a visible window).
    Keep,
    /// Cancel/retire the hidden background request without poisoning decline memory.
    WithdrawQuiet,
}

/// Decides how to handle a verification request that was not answered from a saved pass.
pub(crate) fn decide_incoming_verify(playback_quiet: bool) -> IncomingVerifyDecision {
    if playback_quiet {
        IncomingVerifyDecision::DeferQuiet
    } else {
        IncomingVerifyDecision::RouteNormally
    }
}

/// Decides how to handle a newly arrived `WebViewResolver` request.
pub(crate) fn decide_incoming_resolve(playback_quiet: bool) -> IncomingResolveDecision {
    if playback_quiet {
        IncomingResolveDecision::FinishEmpty
    } else {
        IncomingResolveDecision::RunInHelper
    }
}

/// Decides whether an in-flight verification request should be withdrawn when Playback Quiet Mode
/// activates. Visible or viewer-initiated (`interactive == true`) checks are never yanked away.
pub(crate) fn decide_in_flight_verify(
    playback_quiet: bool,
    interactive: bool,
) -> InFlightVerifyDecision {
    if playback_quiet && !interactive {
        InFlightVerifyDecision::WithdrawQuiet
    } else {
        InFlightVerifyDecision::Keep
    }
}

/// True when a playback-park request can safely terminate the helper process now.
pub(crate) fn should_park_helper(
    park_requested: bool,
    active_requests: usize,
    active_resolves: usize,
    helper_running: bool,
) -> bool {
    park_requested && helper_running && active_requests == 0 && active_resolves == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn incoming_verify_defers_only_in_playback_quiet_mode() {
        assert_eq!(
            decide_incoming_verify(false),
            IncomingVerifyDecision::RouteNormally
        );
        assert_eq!(
            decide_incoming_verify(true),
            IncomingVerifyDecision::DeferQuiet
        );
    }

    #[test]
    fn incoming_resolve_finishes_empty_only_in_playback_quiet_mode() {
        assert_eq!(
            decide_incoming_resolve(false),
            IncomingResolveDecision::RunInHelper
        );
        assert_eq!(
            decide_incoming_resolve(true),
            IncomingResolveDecision::FinishEmpty
        );
    }

    #[test]
    fn in_flight_verify_preserves_interactive_checks_and_withdraws_hidden_ones() {
        assert_eq!(
            decide_in_flight_verify(false, false),
            InFlightVerifyDecision::Keep
        );
        assert_eq!(
            decide_in_flight_verify(false, true),
            InFlightVerifyDecision::Keep
        );
        assert_eq!(
            decide_in_flight_verify(true, true),
            InFlightVerifyDecision::Keep
        );
        assert_eq!(
            decide_in_flight_verify(true, false),
            InFlightVerifyDecision::WithdrawQuiet
        );
    }

    #[test]
    fn should_park_helper_requires_request_running_helper_and_no_active_work() {
        assert!(should_park_helper(true, 0, 0, true));
        assert!(!should_park_helper(false, 0, 0, true));
        assert!(!should_park_helper(true, 0, 0, false));
        assert!(!should_park_helper(true, 1, 0, true));
        assert!(!should_park_helper(true, 0, 1, true));
    }
}
