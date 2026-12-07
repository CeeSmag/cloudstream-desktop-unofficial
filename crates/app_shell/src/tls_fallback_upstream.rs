//! Upstream wrapper that falls back to the sidecar's browser-TLS client on HTTP 403.
//!
//! Hosts that respond normally stay on the native Rust upstream (`primary`) with zero IPC overhead.
//! Only hosts that return HTTP `403` and succeed via the sidecar's direct browser-TLS client are
//! remembered for the proxy session, so playlists on TLS-fingerprinted hosts use browser TLS while
//! media segment CDN hosts stay on the native upstream.

use std::collections::HashSet;
use std::sync::{Arc, Mutex, PoisonError};

use app_services::InterceptedFetcher;
use core_model::redact_url;
use extension_api::{GatewayError, InterceptedRequest, ProviderGateway, VideoInterceptorId};
use stream_proxy::{Hop, HopResponse, Upstream, UpstreamError};

/// Upper bound on remembered TLS-fallback hosts per proxy session so memory stays bounded.
const MAX_TLS_HOSTS: usize = 128;

#[derive(Default)]
struct HandleState {
    generation: u64,
    id: Option<VideoInterceptorId>,
}

/// Proxies hops via `primary`, promoting individual hosts to a lazily opened direct browser-TLS
/// sidecar client when `primary` receives HTTP `403`.
pub(crate) struct TlsFallbackUpstream {
    primary: Arc<dyn Upstream>,
    gateway: Arc<dyn ProviderGateway>,
    tls_hosts: Mutex<HashSet<String>>,
    handle: Mutex<HandleState>,
}

impl TlsFallbackUpstream {
    pub(crate) fn new(primary: Arc<dyn Upstream>, gateway: Arc<dyn ProviderGateway>) -> Self {
        Self {
            primary,
            gateway,
            tls_hosts: Mutex::new(HashSet::new()),
            handle: Mutex::new(HandleState::default()),
        }
    }

    /// Releases any lazily opened direct browser-TLS client handle so the sidecar worker can park.
    /// Safe to call multiple times or concurrently with in-flight requests.
    pub(crate) fn close(&self) {
        let taken = {
            let mut state = self.handle.lock().unwrap_or_else(PoisonError::into_inner);
            state.generation = state.generation.wrapping_add(1);
            state.id.take()
        };
        if let Some(id) = taken {
            if let Err(error) = self.gateway.close_video_interceptor(&id) {
                tracing::debug!(%error, "could not close direct browser-TLS proxy client");
            }
        }
    }

    fn uses_tls(&self, host: &str) -> bool {
        self.tls_hosts
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .contains(host)
    }

    fn remember_tls_host(&self, host: String) {
        let mut guard = self
            .tls_hosts
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if guard.len() >= MAX_TLS_HOSTS && !guard.contains(&host) {
            guard.clear();
        }
        guard.insert(host);
    }

    /// Returns the active direct browser-TLS handle, opening one lazily outside the mutex.
    /// If `close()` races with opening, the freshly opened handle is closed immediately.
    fn ensure_handle(&self) -> Result<Option<VideoInterceptorId>, GatewayError> {
        let my_gen = {
            let state = self.handle.lock().unwrap_or_else(PoisonError::into_inner);
            if let Some(id) = &state.id {
                return Ok(Some(id.clone()));
            }
            state.generation
        };
        let Some(opened) = self.gateway.open_direct_tls_client()? else {
            return Ok(None);
        };
        let (chosen, redundant) = {
            let mut state = self.handle.lock().unwrap_or_else(PoisonError::into_inner);
            if state.generation != my_gen {
                (None, Some(opened))
            } else if let Some(existing) = &state.id {
                (Some(existing.clone()), Some(opened))
            } else {
                state.id = Some(opened.clone());
                (Some(opened), None)
            }
        };
        if let Some(extra) = redundant {
            let _ = self.gateway.close_video_interceptor(&extra);
        }
        Ok(chosen)
    }

    /// Clears a cached handle after a transport failure (e.g. sidecar restart) so the next request
    /// opens a fresh one rather than wedging on a dead ID.
    fn invalidate_handle(&self, stale: &VideoInterceptorId) {
        let mut state = self.handle.lock().unwrap_or_else(PoisonError::into_inner);
        if state.id.as_ref() == Some(stale) {
            state.id = None;
        }
    }

    fn fetch_via_tls(&self, hop: &Hop) -> Result<Option<HopResponse>, GatewayError> {
        let Some(id) = self.ensure_handle()? else {
            return Ok(None);
        };
        let request = InterceptedRequest {
            url: hop.url.clone(),
            headers: hop.headers.clone(),
            range: hop.range.clone(),
        };
        let fetcher = InterceptedFetcher::new(Arc::clone(&self.gateway), id.clone());
        match fetcher.fetch(&request) {
            Ok(response) => Ok(Some(HopResponse {
                status: response.status,
                headers: response.headers,
                body: response.body,
            })),
            Err(error) => {
                if matches!(error, GatewayError::Transport(_)) {
                    self.invalidate_handle(&id);
                }
                Err(error)
            }
        }
    }

    fn get_remembered_tls(&self, hop: &Hop) -> Result<HopResponse, UpstreamError> {
        match self.fetch_via_tls(hop) {
            Ok(Some(response)) => Ok(response),
            Ok(None) => self.primary.get(hop),
            Err(error) => {
                let target = redact_url(&hop.url);
                tracing::warn!(
                    target = %target,
                    %error,
                    "browser-TLS upstream request failed"
                );
                Err(UpstreamError::Request {
                    host: target,
                    reason: error.to_string(),
                })
            }
        }
    }
}

impl Drop for TlsFallbackUpstream {
    fn drop(&mut self) {
        self.close();
    }
}

impl Upstream for TlsFallbackUpstream {
    fn get(&self, hop: &Hop) -> Result<HopResponse, UpstreamError> {
        let host = host_of(&hop.url);
        if host.as_deref().is_some_and(|h| self.uses_tls(h)) {
            return self.get_remembered_tls(hop);
        }
        let first = self.primary.get(hop)?;
        if first.status != 403 {
            return Ok(first);
        }
        match self.fetch_via_tls(hop) {
            Ok(Some(retry)) if retry.status != 403 => {
                if let Some(h) = host {
                    self.remember_tls_host(h);
                }
                tracing::info!(
                    target = %redact_url(&hop.url),
                    status = retry.status,
                    "stream proxy host promoted to browser-TLS fallback after HTTP 403"
                );
                Ok(retry)
            }
            Ok(Some(_) | None) => Ok(first),
            Err(error) => {
                tracing::debug!(
                    target = %redact_url(&hop.url),
                    %error,
                    "browser-TLS fallback failed after HTTP 403; returning original response"
                );
                Ok(first)
            }
        }
    }
}

fn host_of(url: &str) -> Option<String> {
    let (_, after_scheme) = url.split_once("://")?;
    let authority = after_scheme.split(['/', '?', '#']).next()?;
    let host_port = authority
        .rsplit_once('@')
        .map_or(authority, |(_, rest)| rest);
    let host = if host_port.starts_with('[') {
        let end = host_port.find(']')?;
        host_port.get(..=end)?
    } else {
        host_port.split(':').next()?
    };
    if host.is_empty() {
        None
    } else {
        Some(host.to_ascii_lowercase())
    }
}

#[cfg(test)]
#[path = "tls_fallback_upstream_tests.rs"]
mod tests;
