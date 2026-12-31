//! Fetches an address of the stream the way the player would: following redirects, and trying
//! again where a host is known to need it.

use std::io::Read;

use crate::header_policy::HeaderPolicy;
use crate::patience::{Failing, Patience};
use crate::resolve_reference::resolve_reference;
use crate::upstream::{Hop, HopResponse, Upstream, UpstreamError};
use crate::url_parts::{host_of, is_http};

/// How many redirects are followed before giving up.
pub(crate) const MAX_REDIRECTS: usize = 5;

/// Statuses with which hosts refuse a `Range` request; the answer to the same request without it
/// is usually the whole file, which the player copes with.
const RANGE_REFUSED: &[u16] = &[400, 403, 405, 416];

/// The final answer: where it came from (relative addresses in it resolve against that), its
/// status, headers and body.
pub(crate) struct OriginResponse {
    pub(crate) status: u16,
    pub(crate) headers: Vec<(String, String)>,
    pub(crate) final_url: String,
    pub(crate) body: Box<dyn Read + Send>,
}

impl OriginResponse {
    /// The value of a response header, whatever its case.
    pub(crate) fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(own, _)| own.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }
}

fn is_redirect(status: u16) -> bool {
    matches!(status, 301 | 302 | 303 | 307 | 308)
}

/// What is asked of a host to see whether it is there: hardly anything.
const FIRST_BYTE: &str = "bytes=0-0";

/// How one stream asks its hosts.
#[derive(Clone, Copy)]
pub(crate) struct Origin<'a> {
    pub(crate) upstream: &'a dyn Upstream,
    pub(crate) headers: &'a HeaderPolicy,
    pub(crate) patience: &'a Patience,
}

impl Origin<'_> {
    /// Fetches `url` (optionally only the part `range`), following redirects. A host that refuses
    /// the range is asked again without it. A request that fails on the way is asked again as long
    /// as the stream's [`Patience`] lasts: once while the stream is opened.
    pub(crate) fn fetch(
        &self,
        url: &str,
        range: Option<&str>,
    ) -> Result<OriginResponse, UpstreamError> {
        let mut failing = None;
        loop {
            let error = match self.ask(url, range) {
                Ok(response) => return Ok(response),
                Err(error) => error,
            };
            let lost_host = match &error {
                UpstreamError::Request { host, .. } => host.as_str(),
                // No host by that name ever answered, so this is tried once more only.
                UpstreamError::NotAsked { .. } => "",
                _ => return Err(error),
            };
            tracing::debug!(%error, "a request to the stream's host failed");
            let failing = failing.get_or_insert_with(Failing::new);
            if !self.may_ask_again(lost_host, failing) {
                if failing.is_only_this_piece(self.patience) {
                    self.patience.note_bad_piece(url, range);
                }
                return Err(error);
            }
        }
    }

    /// Waits until `host` is there again; false when nobody waits any more, or when it has been
    /// there all along.
    fn may_ask_again(&self, host: &str, failing: &mut Failing) -> bool {
        while self.patience.wait(host, failing) {
            let Some(known) = self.patience.known_address(host) else {
                return true;
            };
            if self.hop(&known, Some(FIRST_BYTE)).is_ok() {
                failing.host_is_there();
                return !failing.is_only_this_piece(self.patience);
            }
            self.patience.lost(host, failing);
        }
        false
    }

    fn ask(&self, url: &str, range: Option<&str>) -> Result<OriginResponse, UpstreamError> {
        let response = self.follow(url, range)?;
        if range.is_none() || !RANGE_REFUSED.contains(&response.status) {
            return Ok(response);
        }
        tracing::debug!(
            status = response.status,
            "the host refused the range; asking for the whole file"
        );
        self.follow(url, None)
    }

    /// Asks `start`, then wherever it redirects to, with the headers the policy allows for each
    /// address.
    fn follow(&self, start: &str, range: Option<&str>) -> Result<OriginResponse, UpstreamError> {
        let mut url = start.to_owned();
        for _ in 0..=MAX_REDIRECTS {
            let response = self.hop(&url, range)?;
            if !is_redirect(response.status) {
                return Ok(finished(response, url));
            }
            url = redirect_target(&response, &url)?;
        }
        Err(UpstreamError::TooManyRedirects(MAX_REDIRECTS))
    }

    /// Asks one address; the stream's patience learns whether its host answers.
    fn hop(&self, url: &str, range: Option<&str>) -> Result<HopResponse, UpstreamError> {
        let host = host_of(url).unwrap_or_default();
        let hop = Hop {
            headers: self.headers.for_url(url),
            range: range.map(str::to_owned),
            url: url.to_owned(),
        };
        match self.upstream.get(&hop) {
            Ok(response) => {
                self.patience.answered(&host, url);
                Ok(response)
            }
            Err(UpstreamError::Request { reason, .. }) => {
                self.patience.failed(&host, url);
                Err(UpstreamError::Request { host, reason })
            }
            Err(other) => Err(other),
        }
    }
}

fn finished(response: HopResponse, final_url: String) -> OriginResponse {
    OriginResponse {
        status: response.status,
        headers: response.headers,
        final_url,
        body: response.body,
    }
}

/// Where a redirect from `from` leads; only `http` and `https` addresses are followed.
fn redirect_target(response: &HopResponse, from: &str) -> Result<String, UpstreamError> {
    let location = response
        .header("location")
        .ok_or(UpstreamError::BadRedirect)?;
    resolve_reference(from, location)
        .filter(|target| is_http(target))
        .ok_or(UpstreamError::BadRedirect)
}

#[cfg(test)]
#[path = "origin_fetch_tests.rs"]
mod tests;
