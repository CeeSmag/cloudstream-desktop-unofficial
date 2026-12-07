//! Probes streams that require a provider's `MainAPI.getVideoInterceptor` hook, closing the
//! interceptor as soon as the first bytes have been checked.

use std::io::Read;
use std::sync::Arc;

use core_model::{redact_url, PlayableLink};
use extension_api::{GatewayError, InterceptedRequest, ProviderGateway, VideoInterceptorId};
use extension_repo::{names_byte_ranges, ProbeResponse, RangeAnswer, RepoError};

use crate::video_interception::InterceptedFetcher;

/// Same initial byte cap as `extension_repo::UreqProbe`.
const PROBE_BYTES: u64 = 32 * 1024;
/// Same open-ended range libmpv and `UreqProbe` ask for.
const PLAYER_RANGE: &str = "bytes=0-";
/// Statuses with which hosts refuse a `Range` header.
const RANGE_REFUSED: &[u16] = &[400, 403, 405, 416];
/// Redirect statuses followed when probing via a non-redirecting interceptor client.
const REDIRECT_STATUSES: &[u16] = &[301, 302, 303, 307, 308];
/// Maximum redirect hops followed during a probe.
const MAX_PROBE_REDIRECTS: usize = 5;

struct CloseOnDrop<'a> {
    gateway: &'a dyn ProviderGateway,
    id: VideoInterceptorId,
}

impl Drop for CloseOnDrop<'_> {
    fn drop(&mut self) {
        if let Err(error) = self.gateway.close_video_interceptor(&self.id) {
            tracing::debug!(
                id = self.id.as_str(),
                %error,
                "could not close probe video interceptor"
            );
        }
    }
}

/// If `link`'s provider supplies a video interceptor, probes `link` through it and closes the
/// interceptor before returning. Returns `None` when no interceptor applies (or the runtime does
/// not support interceptors), so the caller falls back to direct HTTP probing.
pub(crate) fn probe_via_interceptor(
    gateway: &Arc<dyn ProviderGateway>,
    link: &PlayableLink,
    headers: &[(String, String)],
) -> Option<Result<ProbeResponse, RepoError>> {
    let id = match gateway.open_video_interceptor(link) {
        Ok(Some(id)) => id,
        Ok(None) | Err(GatewayError::Unavailable(_)) => return None,
        Err(error) => {
            tracing::warn!(
                source = %link.source,
                url = %redact_url(&link.url),
                %error,
                "could not open video interceptor for stream check; falling back to plain probe"
            );
            return None;
        }
    };
    let _guard = CloseOnDrop {
        gateway: &**gateway,
        id: id.clone(),
    };
    let fetcher = InterceptedFetcher::new(Arc::clone(gateway), id);
    Some(probe_with_range_fallback(&fetcher, &link.url, headers))
}

/// Probes `url` through the runtime's provider-agnostic browser-TLS client (Conscrypt/OkHttp) and
/// closes the handle before returning. Used as a fallback when plain Rustls probing gets HTTP 403.
pub(crate) fn probe_via_direct_tls(
    gateway: &Arc<dyn ProviderGateway>,
    url: &str,
    headers: &[(String, String)],
) -> Option<Result<ProbeResponse, RepoError>> {
    let id = match gateway.open_direct_tls_client() {
        Ok(Some(id)) => id,
        Ok(None) | Err(GatewayError::Unavailable(_)) => return None,
        Err(error) => {
            tracing::debug!(
                url = %redact_url(url),
                %error,
                "could not open direct TLS client for 403 stream check fallback"
            );
            return None;
        }
    };
    let _guard = CloseOnDrop {
        gateway: &**gateway,
        id: id.clone(),
    };
    let fetcher = InterceptedFetcher::new(Arc::clone(gateway), id);
    Some(probe_with_range_fallback(&fetcher, url, headers))
}

fn probe_with_range_fallback(
    fetcher: &InterceptedFetcher,
    url: &str,
    headers: &[(String, String)],
) -> Result<ProbeResponse, RepoError> {
    let first = probe_following_redirects(fetcher, url, headers, Some(PLAYER_RANGE))?;
    if RANGE_REFUSED.contains(&first.status) {
        tracing::debug!(
            status = first.status,
            "intercepted probe host refused Range; retrying without Range"
        );
        let second = probe_following_redirects(fetcher, url, headers, None)?;
        return Ok(ProbeResponse {
            range: RangeAnswer::Refused,
            ..second
        });
    }
    Ok(first)
}

fn probe_following_redirects(
    fetcher: &InterceptedFetcher,
    start_url: &str,
    headers: &[(String, String)],
    range: Option<&str>,
) -> Result<ProbeResponse, RepoError> {
    let mut url = start_url.to_owned();
    for _ in 0..=MAX_PROBE_REDIRECTS {
        let req = InterceptedRequest {
            url: url.clone(),
            headers: headers.to_vec(),
            range: range.map(str::to_owned),
        };
        let mut resp = fetcher.fetch(&req).map_err(|error| RepoError::Download {
            url: url.clone(),
            reason: error.to_string(),
        })?;
        if REDIRECT_STATUSES.contains(&resp.status) {
            url = next_redirect_url(&url, &resp.headers)?;
            continue;
        }
        return read_probe_response(&url, &mut resp);
    }
    Err(RepoError::Download {
        url,
        reason: format!("more than {MAX_PROBE_REDIRECTS} redirects"),
    })
}

fn next_redirect_url(base: &str, headers: &[(String, String)]) -> Result<String, RepoError> {
    let location = header_value(headers, "location").ok_or_else(|| RepoError::Download {
        url: base.to_owned(),
        reason: "redirect missing Location header".to_owned(),
    })?;
    let resolved = resolve_redirect(base, location).ok_or_else(|| RepoError::Download {
        url: base.to_owned(),
        reason: "unusable redirect Location".to_owned(),
    })?;
    Ok(resolved)
}

fn resolve_redirect(base: &str, location: &str) -> Option<String> {
    let trimmed = location.trim();
    if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
        return Some(trimmed.to_owned());
    }
    let scheme_end = base.find("://")?;
    let scheme = base.get(..scheme_end)?;
    if trimmed.starts_with("//") {
        return Some(format!("{scheme}:{trimmed}"));
    }
    let after_scheme = base.get(scheme_end + 3..)?;
    let origin_len = after_scheme.find('/').unwrap_or(after_scheme.len());
    let origin = base.get(..scheme_end + 3 + origin_len)?;
    if trimmed.starts_with('/') {
        return Some(format!("{origin}{trimmed}"));
    }
    let prefix = base.rfind('/').and_then(|slash| base.get(..=slash))?;
    Some(format!("{prefix}{trimmed}"))
}

fn read_probe_response(
    url: &str,
    resp: &mut crate::video_interception::InterceptedStreamResponse,
) -> Result<ProbeResponse, RepoError> {
    let content_type = header_value(&resp.headers, "content-type")
        .unwrap_or_default()
        .to_owned();
    let total_bytes = total_size(
        resp.status,
        header_value(&resp.headers, "content-range"),
        header_value(&resp.headers, "content-length"),
    );
    let mut head = Vec::new();
    (&mut resp.body)
        .take(PROBE_BYTES)
        .read_to_end(&mut head)
        .map_err(|error| RepoError::Download {
            url: url.to_owned(),
            reason: error.to_string(),
        })?;
    Ok(ProbeResponse {
        status: resp.status,
        content_type,
        head,
        total_bytes,
        range: RangeAnswer::of_status(resp.status),
        accepts_ranges: header_value(&resp.headers, "accept-ranges").is_some_and(names_byte_ranges),
    })
}

fn header_value<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
    headers
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case(name))
        .map(|(_, v)| v.as_str())
}

fn total_size(
    status: u16,
    content_range: Option<&str>,
    content_length: Option<&str>,
) -> Option<u64> {
    if status == 206 {
        return content_range
            .and_then(|value| value.rsplit('/').next())
            .and_then(|total| total.trim().parse::<u64>().ok());
    }
    if status == 200 {
        return content_length.and_then(|value| value.trim().parse::<u64>().ok());
    }
    None
}
