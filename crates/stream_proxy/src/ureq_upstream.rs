//! `Upstream` over `ureq`, with timeouts on every step, no redirects of its own, and per-host
//! IPv4 fallback when a dual-stack host blocks IPv6 with HTTP 403.

use std::collections::HashSet;
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use crate::upstream::{Hop, HopResponse, Upstream, UpstreamError};
use crate::url_parts::host_of;

/// How long a connection may take to open.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
/// How long a name lookup may take.
const RESOLVE_TIMEOUT: Duration = Duration::from_secs(5);
/// How long the host may stay silent while answering or while sending the body. Pieces of a
/// stream are small and a host that stops for longer than this has failed.
const SILENCE_TIMEOUT: Duration = Duration::from_secs(20);
/// Upper bound on remembered IPv4-preferred hosts so memory stays bounded across long sessions.
const MAX_IPV4_HOSTS: usize = 256;

/// Makes the requests with `ureq`, falling back to IPv4 on HTTP 403 for DNS hostnames.
pub(crate) struct UreqUpstream {
    agent: ureq::Agent,
    ipv4_agent: ureq::Agent,
    ipv4_hosts: Mutex<HashSet<String>>,
}

impl UreqUpstream {
    /// An agent that honours the system's proxy settings, like the player does.
    pub(crate) fn new() -> Self {
        Self {
            agent: build_agent(ureq::Agent::config_builder(), ureq::config::IpFamily::Any),
            ipv4_agent: build_agent(
                ureq::Agent::config_builder(),
                ureq::config::IpFamily::Ipv4Only,
            ),
            ipv4_hosts: Mutex::new(HashSet::new()),
        }
    }

    /// An agent that never uses a proxy (tests talk to a server on this PC).
    #[cfg(test)]
    pub(crate) fn without_proxy() -> Self {
        Self {
            agent: build_agent(
                ureq::Agent::config_builder().proxy(None),
                ureq::config::IpFamily::Any,
            ),
            ipv4_agent: build_agent(
                ureq::Agent::config_builder().proxy(None),
                ureq::config::IpFamily::Ipv4Only,
            ),
            ipv4_hosts: Mutex::new(HashSet::new()),
        }
    }

    fn prefers_ipv4(&self, host: &str) -> bool {
        self.ipv4_hosts
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .contains(host)
    }

    fn remember_ipv4(&self, host: String) {
        let mut guard = self
            .ipv4_hosts
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if guard.len() >= MAX_IPV4_HOSTS && !guard.contains(&host) {
            guard.clear();
        }
        guard.insert(host);
    }
}

fn build_agent(
    builder: ureq::config::ConfigBuilder<ureq::typestate::AgentScope>,
    family: ureq::config::IpFamily,
) -> ureq::Agent {
    builder
        .ip_family(family)
        .max_redirects(0)
        .http_status_as_error(false)
        .timeout_connect(Some(CONNECT_TIMEOUT))
        .timeout_resolve(Some(RESOLVE_TIMEOUT))
        .timeout_per_read(Some(SILENCE_TIMEOUT))
        .build()
        .into()
}

fn is_dns_host(host: &str) -> bool {
    !host.is_empty() && !host.starts_with('[') && host.parse::<std::net::IpAddr>().is_err()
}

fn send_hop(agent: &ureq::Agent, hop: &Hop) -> Result<HopResponse, UpstreamError> {
    let mut request = agent.get(hop.url.as_str());
    for (name, value) in &hop.headers {
        request = request.header(name.as_str(), value.as_str());
    }
    if let Some(range) = &hop.range {
        request = request.header("Range", range.as_str());
    }
    let response = request.call().map_err(|error| UpstreamError::Request {
        host: host_of(&hop.url).unwrap_or_default(),
        reason: error.to_string(),
    })?;
    let status = response.status().as_u16();
    let headers = response
        .headers()
        .iter()
        .filter_map(|(name, value)| {
            Some((name.as_str().to_owned(), value.to_str().ok()?.to_owned()))
        })
        .collect();
    Ok(HopResponse {
        status,
        headers,
        body: Box::new(response.into_body().into_reader()),
    })
}

impl Upstream for UreqUpstream {
    fn get(&self, hop: &Hop) -> Result<HopResponse, UpstreamError> {
        let host = host_of(&hop.url).unwrap_or_default();
        if !host.is_empty() && self.prefers_ipv4(&host) {
            return send_hop(&self.ipv4_agent, hop);
        }
        let first = send_hop(&self.agent, hop)?;
        if first.status == 403 && is_dns_host(&host) {
            tracing::debug!(%host, "upstream host returned 403; retrying over IPv4");
            if let Ok(retry) = send_hop(&self.ipv4_agent, hop) {
                if retry.status != 403 {
                    self.remember_ipv4(host);
                    return Ok(retry);
                }
            }
        }
        Ok(first)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Barrier};
    use std::thread;

    use super::*;

    #[test]
    fn dns_host_check_excludes_ip_literals() {
        assert!(is_dns_host("cdn.example.test"));
        assert!(!is_dns_host("127.0.0.1"));
        assert!(!is_dns_host("[::1]"));
        assert!(!is_dns_host("::1"));
        assert!(!is_dns_host(""));
    }

    #[test]
    fn race_remember_ipv4_stays_bounded_under_concurrent_writers() {
        let upstream = Arc::new(UreqUpstream::without_proxy());
        let barrier = Arc::new(Barrier::new(4));
        let handles: Vec<_> = (0..4)
            .map(|worker| {
                let upstream = Arc::clone(&upstream);
                let barrier = Arc::clone(&barrier);
                thread::spawn(move || {
                    barrier.wait();
                    for idx in 0..120usize {
                        let host = format!("host-{worker}-{idx}.example.test");
                        upstream.remember_ipv4(host.clone());
                        let _ = upstream.prefers_ipv4(&host);
                    }
                })
            })
            .collect();
        for handle in handles {
            handle.join().expect("join");
        }
        let len = upstream.ipv4_hosts.lock().expect("lock").len();
        assert!(len <= MAX_IPV4_HOSTS, "host table exceeded bound: {len}");
    }
}
