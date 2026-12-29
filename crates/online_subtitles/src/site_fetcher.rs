//! One HTTPS request to a site, following its redirects step by step so each is checked.

use std::io::Read;
use std::net::SocketAddr;
use std::time::Duration;

use ureq::config::Config;
use ureq::unversioned::resolver::{DefaultResolver, ResolvedSocketAddrs, Resolver};
use ureq::unversioned::transport::{DefaultConnector, NextTimeout};

use crate::site_address::{is_public, is_public_https};
use crate::site_pauses::Allowance;
use crate::subtitle_site::SiteError;

/// How long one step may take in all; nothing waits for it but the search itself.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(8);
/// How long connecting may take.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(4);
/// Redirects followed before giving up (the site sends downloads on once).
const MAX_REDIRECTS: usize = 3;
/// The same as for the other databases the app asks (`skip_times`): the app, not the viewer.
const USER_AGENT: &str = "CloudStream-rs";

/// What a site answered.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SiteReply {
    /// The status code.
    pub status: u16,
    /// How much more may be asked.
    pub allowance: Allowance,
    /// The body.
    pub body: Vec<u8>,
}

/// Gets what an address answers with. A refusal is an answer; only no answer is an error.
pub trait SiteFetcher: Send + Sync {
    /// Asks `address`, accepting at most `max_bytes`.
    fn get(&self, address: &str, max_bytes: u64) -> Result<SiteReply, SiteError>;
}

/// [`SiteFetcher`] backed by `ureq`, which never connects to a computer in the own network.
pub struct UreqSiteFetcher {
    agent: ureq::Agent,
    /// Which addresses a redirect may lead to.
    allow: fn(&str) -> bool,
}

impl Default for UreqSiteFetcher {
    fn default() -> Self {
        let agent = ureq::Agent::with_parts(
            configuration(),
            DefaultConnector::default(),
            PublicOnly::default(),
        );
        Self {
            agent,
            allow: is_public_https,
        }
    }
}

fn configuration() -> Config {
    ureq::Agent::config_builder()
        .timeout_global(Some(REQUEST_TIMEOUT))
        .timeout_connect(Some(CONNECT_TIMEOUT))
        .max_redirects(0)
        .http_status_as_error(false)
        .build()
}

impl UreqSiteFetcher {
    /// The body of an answer, read up to `max_bytes`.
    fn read(
        response: ureq::http::Response<ureq::Body>,
        max_bytes: u64,
    ) -> Result<SiteReply, SiteError> {
        let status = response.status().as_u16();
        let allowance = allowance_of(&response);
        let mut body = Vec::new();
        response
            .into_body()
            .into_reader()
            .take(max_bytes.saturating_add(1))
            .read_to_end(&mut body)
            .map_err(|error| network(&error.to_string()))?;
        if u64::try_from(body.len()).unwrap_or(u64::MAX) > max_bytes {
            return Err(SiteError::Unreadable {
                reason: format!("larger than {max_bytes} bytes"),
            });
        }
        Ok(SiteReply {
            status,
            allowance,
            body,
        })
    }
}

impl SiteFetcher for UreqSiteFetcher {
    fn get(&self, address: &str, max_bytes: u64) -> Result<SiteReply, SiteError> {
        let mut current = address.to_owned();
        for _ in 0..=MAX_REDIRECTS {
            if !(self.allow)(&current) {
                return Err(SiteError::Forbidden {
                    reason: "not an HTTPS address on the internet",
                });
            }
            let response = self
                .agent
                .get(&current)
                .header("User-Agent", USER_AGENT)
                .call()
                .map_err(|error| network(&error.to_string()))?;
            let status = response.status().as_u16();
            if !matches!(status, 301 | 302 | 303 | 307 | 308) {
                return Self::read(response, max_bytes);
            }
            let location = header(&response, "location").unwrap_or_default();
            current = next_address(&current, &location).ok_or(SiteError::Forbidden {
                reason: "a redirect that leads nowhere",
            })?;
        }
        Err(SiteError::Forbidden {
            reason: "too many redirects",
        })
    }
}

/// Where a redirect from `current` leads: an address of its own, or a path on the same host.
fn next_address(current: &str, location: &str) -> Option<String> {
    let location = location.trim();
    if location.contains("://") {
        return Some(location.to_owned());
    }
    let (scheme, rest) = current.split_once("://")?;
    let host = rest.split(['/', '?', '#']).next()?;
    match location.strip_prefix("//") {
        Some(other_host) => Some(format!("{scheme}://{other_host}")),
        None => location
            .starts_with('/')
            .then(|| format!("{scheme}://{host}{location}")),
    }
}

/// ureq's messages can hold the address; only what went wrong is kept.
fn network(message: &str) -> SiteError {
    let reason = message
        .split_whitespace()
        .filter(|word| !word.contains("://"))
        .collect::<Vec<_>>()
        .join(" ");
    SiteError::Network { reason }
}

fn header(response: &ureq::http::Response<ureq::Body>, name: &str) -> Option<String> {
    let value = response.headers().get(name)?;
    value.to_str().ok().map(str::to_owned)
}

fn allowance_of(response: &ureq::http::Response<ureq::Body>) -> Allowance {
    let number = |name| header(response, name).and_then(|text| text.trim().parse().ok());
    Allowance {
        remaining: number("ratelimit-remaining"),
        reset_s: number("ratelimit-reset"),
        retry_after_s: number("retry-after"),
    }
}

/// Looks names up like ureq does, but leaves out every address in the own network: a public name
/// may lead there too.
#[derive(Debug, Default)]
struct PublicOnly {
    inner: DefaultResolver,
}

impl Resolver for PublicOnly {
    fn resolve(
        &self,
        uri: &ureq::http::Uri,
        config: &Config,
        timeout: NextTimeout,
    ) -> Result<ResolvedSocketAddrs, ureq::Error> {
        let found = self.inner.resolve(uri, config, timeout)?;
        let mut public = self.empty();
        for address in found.iter().filter(|address| is_allowed(address)) {
            public.push(*address);
        }
        if public.is_empty() {
            return Err(ureq::Error::HostNotFound);
        }
        Ok(public)
    }
}

fn is_allowed(address: &SocketAddr) -> bool {
    is_public(address.ip())
}

#[cfg(test)]
#[path = "site_fetcher_tests.rs"]
mod tests;
