//! Settings > Preferences > "Sources that can't skip ahead": whether the open and the Sources menu
//! use streams whose host sends them only from their start.

use playback_session::SeekPolicy;

use super::bridge_context::BridgeContext;

/// Whether streams that can't skip ahead may be offered and played; on when the setting can't be
/// read, as before the setting existed.
pub(crate) fn allows_from_start(ctx: &BridgeContext) -> bool {
    ctx.services
        .settings
        .allow_from_start_sources()
        .unwrap_or_else(|error| {
            tracing::warn!(%error, "could not read the setting for sources that can't skip ahead");
            true
        })
}

/// The open's policy from the setting.
pub(crate) fn seek_policy(ctx: &BridgeContext) -> SeekPolicy {
    policy_for(allows_from_start(ctx))
}

fn policy_for(allowed: bool) -> SeekPolicy {
    if allowed {
        SeekPolicy::AllowFromStartOnly
    } else {
        SeekPolicy::SeekableOnly
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn policy_for_follows_the_switch() {
        assert_eq!(policy_for(true), SeekPolicy::AllowFromStartOnly);
        assert_eq!(policy_for(false), SeekPolicy::SeekableOnly);
    }
}
