//! What a failed request through a plugin's process says to the stream proxy: a stream that has
//! played waits for a lost connection, but not for a plugin whose own code failed.

use core_model::redact_url;
use extension_api::GatewayError;
use stream_proxy::UpstreamError;

/// What Java and OkHttp throw when the connection is gone (the plugin's process names the class).
const CONNECTION_ERRORS: &[&str] = &[
    "ConnectException",
    "ConnectionShutdownException",
    "EOFException",
    "IOException",
    "InterruptedIOException",
    "NoRouteToHostException",
    "SSLException",
    "SSLHandshakeException",
    "SocketException",
    "SocketTimeoutException",
    "StreamResetException",
    "UnknownHostException",
];

fn is_connection_lost(error: &GatewayError) -> bool {
    match error {
        GatewayError::Timeout { .. } => true,
        GatewayError::Remote { kind, .. } => CONNECTION_ERRORS.contains(&kind.as_str()),
        _ => false,
    }
}

/// `error` of the request for `url`, as the proxy takes it (and writes it to the log).
pub(crate) fn upstream_error(url: &str, error: &GatewayError) -> UpstreamError {
    let (host, reason) = (redact_url(url), error.to_string());
    if is_connection_lost(error) {
        UpstreamError::Request { host, reason }
    } else {
        UpstreamError::NotAsked { host, reason }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn remote(kind: &str) -> GatewayError {
        GatewayError::Remote {
            kind: kind.to_owned(),
            message: "x".to_owned(),
        }
    }

    #[test]
    fn upstream_error_only_a_lost_connection_is_one_the_proxy_waits_for() {
        let url = "https://cdn.test/seg.ts?token=secret";
        let timeout = GatewayError::Timeout {
            method: "intercepted_fetch".to_owned(),
            seconds: 60,
        };
        for lost in [
            remote("UnknownHostException"),
            remote("SocketTimeoutException"),
            timeout,
        ] {
            let error = upstream_error(url, &lost);
            assert!(matches!(error, UpstreamError::Request { .. }), "{lost}");
        }
        let own_faults = [
            remote("NullPointerException"),
            GatewayError::Transport("the process ended".to_owned()),
            GatewayError::Unavailable("no runtime".to_owned()),
        ];
        for own_fault in own_faults {
            let error = upstream_error(url, &own_fault);
            assert!(
                matches!(error, UpstreamError::NotAsked { .. }),
                "{own_fault}"
            );
            assert!(!error.to_string().contains("secret"));
        }
    }
}
