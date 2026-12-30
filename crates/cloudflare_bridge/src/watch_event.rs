//! Events delivered to the Cloudflare banner.

/// Something the UI should show about a verification request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CloudflareEvent {
    /// A pending request is waiting for the viewer's permission.
    NeedsPermission {
        /// The site.
        host: String,
        /// The challenged request.
        id: String,
    },
    /// The viewer approved this host on an active request.
    PermissionGranted {
        /// The site.
        host: String,
    },
    /// The helper is processing the request.
    Verifying {
        /// The pending request.
        id: String,
        /// The site.
        host: String,
    },
    /// The check runs out of the viewer's sight, or its page went after their answer; nothing is asked
    /// of them now.
    Checking {
        /// The pending request.
        id: String,
        /// The site.
        host: String,
    },
    /// The check is on the card, in front of the viewer.
    Shown {
        /// The pending request.
        id: String,
        /// The site.
        host: String,
    },
    /// The check does not go on without the viewer.
    NeedsInput {
        /// The pending request.
        id: String,
        /// The site.
        host: String,
    },
    /// Whether nothing has happened for a while in the page on the card.
    StandsStill {
        /// The pending request.
        id: String,
        /// False when something happened after all.
        is_still: bool,
    },
    /// The request was verified.
    Passed {
        /// The site.
        host: String,
        /// The completed request.
        id: String,
        /// The search that asked had given up already, so what it missed is worth fetching again.
        too_late: bool,
    },
    /// The request was not verified.
    Failed {
        /// The site.
        host: String,
        /// The completed request.
        id: String,
        /// Why, for the viewer.
        reason: String,
        /// Whether the viewer can start a fresh attempt for this challenge.
        retry: bool,
    },
    /// The request expired or was dismissed.
    Dismissed {
        /// The retired request.
        id: String,
    },
    /// A silent `WebViewResolver` request failed because the browser runtime is missing.
    ResolveRuntimeMissing {
        /// The failed resolve request id.
        id: String,
        /// Why the runtime could not start.
        reason: String,
    },
}

impl CloudflareEvent {
    /// The request this event is about, when it is about one.
    pub fn request_id(&self) -> Option<&str> {
        match self {
            Self::NeedsPermission { id, .. }
            | Self::Verifying { id, .. }
            | Self::Checking { id, .. }
            | Self::Shown { id, .. }
            | Self::NeedsInput { id, .. }
            | Self::StandsStill { id, .. }
            | Self::Passed { id, .. }
            | Self::Failed { id, .. }
            | Self::Dismissed { id }
            | Self::ResolveRuntimeMissing { id, .. } => Some(id),
            Self::PermissionGranted { .. } => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_event_names_its_request_when_it_is_about_one() {
        let (id, host) = ("r1".to_owned(), "a.test".to_owned());
        let shown = CloudflareEvent::Shown {
            id: id.clone(),
            host: host.clone(),
        };
        assert_eq!(shown.request_id(), Some("r1"));
        let dismissed = CloudflareEvent::Dismissed { id };
        assert_eq!(dismissed.request_id(), Some("r1"));
        let granted = CloudflareEvent::PermissionGranted { host };
        assert_eq!(granted.request_id(), None);
    }
}
