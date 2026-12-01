//! Thin adapter connecting `app_services::InterceptedFetcher` to `stream_proxy::Upstream` so
//! `stream_proxy` stays free of plugin/gateway dependencies.

use std::sync::Arc;

use app_services::InterceptedFetcher;
use core_model::redact_url;
use extension_api::{InterceptedRequest, ProviderGateway, VideoInterceptorId};
use stream_proxy::{Hop, HopResponse, Upstream, UpstreamError};

/// Executes every hop of a proxied stream session through a plugin's open video interceptor.
pub(crate) struct InterceptedUpstream {
    fetcher: InterceptedFetcher,
}

impl InterceptedUpstream {
    pub(crate) fn new(gateway: Arc<dyn ProviderGateway>, id: VideoInterceptorId) -> Self {
        Self {
            fetcher: InterceptedFetcher::new(gateway, id),
        }
    }
}

impl Upstream for InterceptedUpstream {
    fn get(&self, hop: &Hop) -> Result<HopResponse, UpstreamError> {
        let request = InterceptedRequest {
            url: hop.url.clone(),
            headers: hop.headers.clone(),
            range: hop.range.clone(),
        };
        match self.fetcher.fetch(&request) {
            Ok(response) => Ok(HopResponse {
                status: response.status,
                headers: response.headers,
                body: response.body,
            }),
            Err(error) => {
                let target = redact_url(&hop.url);
                tracing::warn!(
                    target = %target,
                    %error,
                    "intercepted upstream request failed"
                );
                Err(UpstreamError::Request {
                    host: target,
                    reason: error.to_string(),
                })
            }
        }
    }
}

#[cfg(test)]
#[path = "intercepted_upstream_tests.rs"]
mod tests;
