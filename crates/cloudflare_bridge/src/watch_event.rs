//! Events delivered to the Cloudflare banner.

use crate::HelperStatus;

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
    /// A concealed challenge did not auto-pass and needs the viewer to open the window and complete it.
    NeedsInput {
        /// The pending request.
        id: String,
        /// The site.
        host: String,
    },
    /// The request was verified.
    Passed {
        /// The site.
        host: String,
        /// The completed request.
        id: String,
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
            | Self::NeedsInput { id, .. }
            | Self::Passed { id, .. }
            | Self::Failed { id, .. }
            | Self::Dismissed { id }
            | Self::ResolveRuntimeMissing { id, .. } => Some(id),
            Self::PermissionGranted { .. } => None,
        }
    }
}

impl CloudflareEvent {
    /// What the viewer hears of a helper status; a fetch being served is not for the viewer.
    pub(crate) fn from_status(status: HelperStatus) -> Option<Self> {
        match status {
            HelperStatus::WindowOpen { host, id } => Some(Self::Verifying { host, id }),
            HelperStatus::NeedsInput { host, id } => Some(Self::NeedsInput { host, id }),
            HelperStatus::Passed { host, id, .. } => Some(Self::Passed { host, id }),
            HelperStatus::Failed { host, id, reason } => Some(Self::Failed {
                host,
                id,
                reason,
                retry: true,
            }),
            HelperStatus::ResolveDone {
                id,
                gone: true,
                reason,
            } => Some(Self::ResolveRuntimeMissing {
                id,
                reason: reason.unwrap_or_else(|| "browser runtime unavailable".to_owned()),
            }),
            HelperStatus::Fetched { .. } | HelperStatus::ResolveDone { gone: false, .. } => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_status_maps(
        status: HelperStatus,
        expected: Option<CloudflareEvent>,
        expected_id: Option<&str>,
    ) {
        let actual = CloudflareEvent::from_status(status);
        assert_eq!(actual, expected);
        assert_eq!(
            actual.as_ref().and_then(CloudflareEvent::request_id),
            expected_id
        );
    }

    #[test]
    fn from_status_maps_helper_statuses_and_request_ids() {
        assert_status_maps(
            HelperStatus::WindowOpen {
                host: "a.test".into(),
                id: "r1".into(),
            },
            Some(CloudflareEvent::Verifying {
                host: "a.test".into(),
                id: "r1".into(),
            }),
            Some("r1"),
        );
        assert_status_maps(
            HelperStatus::NeedsInput {
                host: "a.test".into(),
                id: "r2".into(),
            },
            Some(CloudflareEvent::NeedsInput {
                host: "a.test".into(),
                id: "r2".into(),
            }),
            Some("r2"),
        );
        assert_status_maps(
            HelperStatus::Fetched {
                host: "a.test".into(),
                id: "f1".into(),
            },
            None,
            None,
        );
    }

    #[test]
    fn from_status_maps_terminal_and_non_status_events() {
        assert_status_maps(
            HelperStatus::Passed {
                host: "a.test".into(),
                id: "r3".into(),
                issued: None,
            },
            Some(CloudflareEvent::Passed {
                host: "a.test".into(),
                id: "r3".into(),
            }),
            Some("r3"),
        );
        assert_status_maps(
            HelperStatus::Failed {
                host: "a.test".into(),
                id: "r4".into(),
                reason: "closed".into(),
            },
            Some(CloudflareEvent::Failed {
                host: "a.test".into(),
                id: "r4".into(),
                reason: "closed".into(),
                retry: true,
            }),
            Some("r4"),
        );
        assert_eq!(
            CloudflareEvent::PermissionGranted {
                host: "a.test".into()
            }
            .request_id(),
            None
        );
        assert_eq!(
            CloudflareEvent::Dismissed { id: "r5".into() }.request_id(),
            Some("r5")
        );
    }
}
