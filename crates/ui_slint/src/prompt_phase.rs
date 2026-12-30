//! What one site's check asks of the viewer, and which of two prompts goes first (pure).

use std::time::{Duration, Instant};

/// How long a terminal `"<host> is verified."` confirmation stays visible when no other check waits.
pub(crate) const VERIFIED_SHOWN: Duration = Duration::from_millis(2_500);

/// How long the card stays open after a tick: until the site has answered it, or has asked once
/// more. A card that closes and comes back a moment later looks like a fault. The check program gives
/// it to the next site a little before.
pub(crate) const CARD_LINGERS: Duration =
    cloudflare_bridge::ANSWER_TIME.saturating_add(Duration::from_millis(500));

/// The phase of one site's Cloudflare verification prompt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum PromptPhase {
    /// The check is on the card, in front of the viewer; `stands_still` when nothing has happened in
    /// it for a while.
    OnCard { stands_still: bool },
    /// The page on the card went, after a tick for instance; the card waits for what follows. Only
    /// the shown prompt is ever in this phase.
    BetweenPages { until: Instant },
    /// The check runs out of the viewer's sight, or has no page for them any more. Nobody needs to know.
    Starting,
    /// Waiting for the viewer to approve opening a verification window for this site.
    NeedsPermission,
    /// The check waits for the viewer, but the card is closed (a video is playing).
    NeedsInput,
    /// A check the viewer started themself is under way.
    Verifying,
    /// The check failed; `can_retry` controls whether the viewer can launch a fresh attempt.
    Failed { reason: String, can_retry: bool },
    /// Brief terminal confirmation shown only when no active check is waiting, until `until`.
    Verified { until: Instant },
}

impl PromptPhase {
    /// Display priority: lower number wins the banner.
    pub(crate) fn priority(&self) -> u8 {
        match self {
            Self::OnCard { .. } | Self::BetweenPages { .. } => 0,
            Self::NeedsPermission => 1,
            Self::NeedsInput => 2,
            Self::Failed { .. } => 3,
            Self::Verifying => 4,
            Self::Verified { .. } => 5,
            Self::Starting => 6,
        }
    }

    /// True when the prompt is actionable or in flight (not a terminal confirmation).
    pub(crate) fn is_active(&self) -> bool {
        !matches!(self, Self::Verified { .. })
    }

    /// True when an `incoming` prompt should immediately take the banner from `self`.
    pub(crate) fn yields_to(&self, incoming: &Self) -> bool {
        match self {
            Self::Verified { .. } => incoming.is_active() && *incoming != Self::Starting,
            Self::Starting => *incoming != Self::Starting,
            Self::Verifying => matches!(
                incoming,
                Self::OnCard { .. } | Self::NeedsPermission | Self::NeedsInput
            ),
            Self::NeedsPermission
            | Self::NeedsInput
            | Self::Failed { .. }
            | Self::BetweenPages { .. } => matches!(incoming, Self::OnCard { .. }),
            Self::OnCard { .. } => false,
        }
    }
}
