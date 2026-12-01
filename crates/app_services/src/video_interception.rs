//! Bridges `ProviderGateway` video interceptor and extractor verifier job handles into streaming
//! `Read` bodies and `PlaybackService` lifecycle hooks.

use std::io::{self, Read};
use std::sync::Arc;

use core_model::{redact_url, PlayableLink};
use extension_api::{
    GatewayError, InterceptedBodyId, InterceptedRequest, ProviderGateway, VerifierJobId,
    VideoInterceptorId,
};

/// Maximum bytes requested per `read_intercepted_body` call (matches sidecar 512 KiB chunk cap).
pub const MAX_INTERCEPTED_CHUNK_BYTES: usize = 512 * 1024;

/// HTTP status, headers, and streaming body returned by [`InterceptedFetcher::fetch`].
pub struct InterceptedStreamResponse {
    /// HTTP status code returned by the origin (or modified by the provider's interceptor).
    pub status: u16,
    /// Response headers in wire order.
    pub headers: Vec<(String, String)>,
    /// Pull-on-demand streaming body; dropping it closes the remote handle cleanly.
    pub body: Box<dyn Read + Send>,
}

/// Executes HTTP GET hops through one open `VideoInterceptorId` and streams response bodies in
/// bounded chunks on demand.
#[derive(Clone)]
pub struct InterceptedFetcher {
    gateway: Arc<dyn ProviderGateway>,
    id: VideoInterceptorId,
}

impl InterceptedFetcher {
    /// Wraps an open interceptor handle `id` owned by `gateway`.
    pub fn new(gateway: Arc<dyn ProviderGateway>, id: VideoInterceptorId) -> Self {
        Self { gateway, id }
    }

    /// Runs `request` through the plugin's interceptor and returns a streaming response body.
    pub fn fetch(
        &self,
        request: &InterceptedRequest,
    ) -> Result<InterceptedStreamResponse, GatewayError> {
        let head = self.gateway.intercepted_fetch(&self.id, request)?;
        let reader = InterceptedBodyReader {
            gateway: Arc::clone(&self.gateway),
            body_id: head.body_id,
            buffer: Vec::new(),
            offset: 0,
            closed: false,
        };
        Ok(InterceptedStreamResponse {
            status: head.status,
            headers: head.headers,
            body: Box::new(reader),
        })
    }
}

struct InterceptedBodyReader {
    gateway: Arc<dyn ProviderGateway>,
    body_id: InterceptedBodyId,
    buffer: Vec<u8>,
    offset: usize,
    closed: bool,
}

impl Read for InterceptedBodyReader {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        if out.is_empty() {
            return Ok(0);
        }
        if self.offset < self.buffer.len() {
            return Ok(self.drain_buffer(out));
        }
        if self.closed {
            return Ok(0);
        }
        let ask = out.len().clamp(1, MAX_INTERCEPTED_CHUNK_BYTES);
        let chunk = self
            .gateway
            .read_intercepted_body(&self.body_id, ask)
            .map_err(|error| {
                self.closed = true;
                io::Error::other(error.to_string())
            })?;
        if chunk.eof {
            self.closed = true;
            return Ok(0);
        }
        self.buffer = chunk.bytes;
        self.offset = 0;
        Ok(self.drain_buffer(out))
    }
}

impl InterceptedBodyReader {
    fn drain_buffer(&mut self, out: &mut [u8]) -> usize {
        let Some(remaining) = self.buffer.get(self.offset..) else {
            return 0;
        };
        let count = remaining.len().min(out.len());
        if let (Some(dst), Some(src)) = (out.get_mut(..count), remaining.get(..count)) {
            dst.copy_from_slice(src);
        }
        self.offset += count;
        if self.offset >= self.buffer.len() {
            self.buffer.clear();
            self.offset = 0;
        }
        count
    }
}

impl Drop for InterceptedBodyReader {
    fn drop(&mut self) {
        if self.closed {
            return;
        }
        self.closed = true;
        if let Err(error) = self.gateway.close_intercepted_body(&self.body_id) {
            tracing::debug!(
                body_id = self.body_id.as_str(),
                %error,
                "could not close intercepted body on drop"
            );
        }
    }
}

/// Lifecycle seam injected into [`crate::PlaybackService`] so playback stays decoupled from
/// `ProviderGateway` while still opening/closing provider video interceptors and verifier jobs.
pub trait PlaybackLinkHooks: Send + Sync {
    /// Opens a provider video interceptor for `link`, returning its handle id when one applies.
    fn open_interceptor(&self, link: &PlayableLink) -> Option<VideoInterceptorId>;
    /// Closes an interceptor handle opened earlier.
    fn close_interceptor(&self, id: &VideoInterceptorId);
    /// Starts `MainAPI.extractorVerifierJob(link.extractor_data)` when applicable.
    fn start_verifier(&self, link: &PlayableLink) -> Option<VerifierJobId>;
    /// Cancels a verifier job started earlier.
    fn cancel_verifier(&self, id: &VerifierJobId);
}

/// No-op [`PlaybackLinkHooks`] used when no extension gateway is wired (e.g. unit tests).
#[derive(Debug, Default)]
pub struct NoOpPlaybackLinkHooks;

impl PlaybackLinkHooks for NoOpPlaybackLinkHooks {
    fn open_interceptor(&self, _link: &PlayableLink) -> Option<VideoInterceptorId> {
        None
    }

    fn close_interceptor(&self, _id: &VideoInterceptorId) {}

    fn start_verifier(&self, _link: &PlayableLink) -> Option<VerifierJobId> {
        None
    }

    fn cancel_verifier(&self, _id: &VerifierJobId) {}
}

/// Production [`PlaybackLinkHooks`] backed by a [`ProviderGateway`].
pub struct GatewayPlaybackLinkHooks {
    gateway: Arc<dyn ProviderGateway>,
}

impl GatewayPlaybackLinkHooks {
    /// Wraps `gateway`.
    pub fn new(gateway: Arc<dyn ProviderGateway>) -> Self {
        Self { gateway }
    }
}

impl PlaybackLinkHooks for GatewayPlaybackLinkHooks {
    fn open_interceptor(&self, link: &PlayableLink) -> Option<VideoInterceptorId> {
        match self.gateway.open_video_interceptor(link) {
            Ok(id) => id,
            Err(GatewayError::Unavailable(_)) => None,
            Err(error) => {
                tracing::warn!(
                    source = %link.source,
                    url = %redact_url(&link.url),
                    %error,
                    "could not open video interceptor; continuing without it"
                );
                None
            }
        }
    }

    fn close_interceptor(&self, id: &VideoInterceptorId) {
        if let Err(error) = self.gateway.close_video_interceptor(id) {
            tracing::debug!(id = id.as_str(), %error, "could not close video interceptor");
        }
    }

    fn start_verifier(&self, link: &PlayableLink) -> Option<VerifierJobId> {
        link.extractor_data.as_ref()?;
        match self.gateway.start_verifier_job(link) {
            Ok(id) => id,
            Err(GatewayError::Unavailable(_)) => None,
            Err(error) => {
                tracing::warn!(
                    source = %link.source,
                    %error,
                    "could not start extractor verifier job"
                );
                None
            }
        }
    }

    fn cancel_verifier(&self, id: &VerifierJobId) {
        if let Err(error) = self.gateway.cancel_verifier_job(id) {
            tracing::debug!(id = id.as_str(), %error, "could not cancel extractor verifier job");
        }
    }
}

#[cfg(test)]
#[path = "video_interception_tests.rs"]
mod tests;
