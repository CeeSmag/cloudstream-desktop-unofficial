//! Downloading a subtitle file from its host.

use std::io::Read;
use std::time::Duration;

use core_model::{redact_url, DEFAULT_STREAM_USER_AGENT};

/// How long one download may take in all; a host slower than this is given up on.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(5);
/// How long connecting may take.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(3);
/// The largest subtitle accepted; real ones are a few hundred kilobytes at most.
const MAX_BYTES: u64 = 8 * 1024 * 1024;

/// Why a download failed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum FetchError {
    /// The host answered with an error status.
    #[error("HTTP {status}")]
    Status {
        /// The status code.
        status: u16,
    },
    /// The host could not be reached or stopped answering.
    #[error("{reason}")]
    Network {
        /// What the network layer said.
        reason: String,
    },
    /// The host was not asked: it wants to be left alone for a while, or the address is not one that
    /// may be asked.
    #[error("not asked: {reason}")]
    NotAsked {
        /// Why not.
        reason: String,
    },
    /// The answer was bigger than any subtitle should be.
    #[error("the file is larger than {MAX_BYTES} bytes")]
    TooLarge,
}

impl FetchError {
    /// Whether trying again may help: a network failure, a busy or failing host. A missing or
    /// forbidden file stays missing or forbidden.
    pub fn is_transient(&self) -> bool {
        match self {
            Self::Network { .. } => true,
            Self::Status { status } => *status == 408 || *status == 429 || *status >= 500,
            Self::TooLarge | Self::NotAsked { .. } => false,
        }
    }
}

/// Downloads the body of a URL.
pub trait SubtitleFetcher: Send + Sync {
    /// Fetches `url`, sending `headers`, and returns the body.
    fn fetch(&self, url: &str, headers: &[(String, String)]) -> Result<Vec<u8>, FetchError>;

    /// Whether the file at `url` may be a playlist that names further addresses to fetch. A
    /// provider's may; a file somebody uploaded to a subtitle site must not send the app anywhere.
    fn may_name_addresses(&self, url: &str) -> bool {
        let _ = url;
        true
    }
}

/// [`SubtitleFetcher`] backed by `ureq`.
pub struct UreqSubtitleFetcher {
    agent: ureq::Agent,
}

impl Default for UreqSubtitleFetcher {
    fn default() -> Self {
        Self::with_timeout(REQUEST_TIMEOUT)
    }
}

impl UreqSubtitleFetcher {
    /// A fetcher that gives up on a download after `timeout` in all.
    pub fn with_timeout(timeout: Duration) -> Self {
        let config = ureq::Agent::config_builder()
            .timeout_global(Some(timeout))
            .timeout_connect(Some(CONNECT_TIMEOUT.min(timeout)))
            .http_status_as_error(false)
            .build();
        Self {
            agent: config.into(),
        }
    }
}

impl SubtitleFetcher for UreqSubtitleFetcher {
    // No `err` here: a refusal or a lost connection is the caller's to judge (the loader retries,
    // the prefetch warns once and opens the host's circuit). Only the host and a fingerprint of the
    // address are logged, never the address itself (it may carry a token).
    #[tracing::instrument(level = "debug", skip_all, fields(url = %redact_url(url)))]
    fn fetch(&self, url: &str, headers: &[(String, String)]) -> Result<Vec<u8>, FetchError> {
        let network = |error: String| FetchError::Network { reason: error };
        let has_ua = headers
            .iter()
            .any(|(name, _)| name.eq_ignore_ascii_case("user-agent"));
        let mut request = self.agent.get(url);
        if !has_ua {
            request = request.header("User-Agent", DEFAULT_STREAM_USER_AGENT);
        }
        for (name, value) in headers {
            request = request.header(name.as_str(), value.as_str());
        }
        let response = request.call().map_err(|error| network(error.to_string()))?;
        let status = response.status().as_u16();
        if !(200..300).contains(&status) {
            tracing::debug!(status, "subtitle host answered with an error status");
            return Err(FetchError::Status { status });
        }
        let mut body = Vec::new();
        response
            .into_body()
            .into_reader()
            .take(MAX_BYTES + 1)
            .read_to_end(&mut body)
            .map_err(|error| network(error.to_string()))?;
        if u64::try_from(body.len()).unwrap_or(u64::MAX) > MAX_BYTES {
            return Err(FetchError::TooLarge);
        }
        Ok(body)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_failures_that_may_pass_are_worth_retrying() {
        let status = |status| FetchError::Status { status };
        assert!(FetchError::Network {
            reason: "timed out".into()
        }
        .is_transient());
        assert!(
            status(429).is_transient() && status(503).is_transient() && status(408).is_transient()
        );
        assert!(!status(404).is_transient() && !status(403).is_transient());
        assert!(!FetchError::TooLarge.is_transient());
        let not_asked = FetchError::NotAsked {
            reason: "wait".into(),
        };
        assert!(!not_asked.is_transient());
    }

    /// Answers one request on a local socket with a body of `length` bytes.
    fn serve_once(length: usize) -> (String, std::thread::JoinHandle<()>) {
        use std::io::{BufRead, BufReader, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
        let url = format!("http://{}/sub.vtt", listener.local_addr().expect("address"));
        let worker = std::thread::spawn(move || {
            let (stream, _) = listener.accept().expect("a request");
            let mut reader = BufReader::new(stream);
            let mut line = String::new();
            while reader.read_line(&mut line).is_ok_and(|read| read > 2) {
                line.clear();
            }
            let head =
                format!("HTTP/1.1 200 OK\r\nContent-Length: {length}\r\nConnection: close\r\n\r\n");
            let stream = reader.get_mut();
            // The reader may hang up once it has read past the limit; that is not a failure here.
            let _ = stream
                .write_all(head.as_bytes())
                .and_then(|()| stream.write_all(&vec![b'a'; length]));
        });
        (url, worker)
    }

    fn fetch_sized(length: usize) -> Result<Vec<u8>, FetchError> {
        let (url, worker) = serve_once(length);
        let result = UreqSubtitleFetcher::default().fetch(&url, &[]);
        worker.join().expect("server thread");
        result
    }

    fn limit() -> usize {
        usize::try_from(MAX_BYTES).expect("fits")
    }

    #[test]
    fn a_large_real_subtitle_comes_back_whole() {
        let body = fetch_sized(2 * 1024 * 1024).expect("downloads");
        assert_eq!(body.len(), 2 * 1024 * 1024);
    }

    #[test]
    fn a_file_of_exactly_the_limit_is_accepted() {
        assert_eq!(fetch_sized(limit()).map(|body| body.len()), Ok(limit()));
    }

    #[test]
    fn a_file_one_byte_over_the_limit_is_refused() {
        assert_eq!(fetch_sized(limit() + 1), Err(FetchError::TooLarge));
    }

    /// Answers one request with `403 Forbidden`.
    fn refuse_once() -> (String, std::thread::JoinHandle<()>) {
        use std::io::{BufRead, BufReader, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
        let url = format!(
            "http://{}/subs/private-path.vtt?token=secret",
            listener.local_addr().expect("address")
        );
        let worker = std::thread::spawn(move || {
            let (stream, _) = listener.accept().expect("a request");
            let mut reader = BufReader::new(stream);
            let mut line = String::new();
            while reader.read_line(&mut line).is_ok_and(|read| read > 2) {
                line.clear();
            }
            let head = "HTTP/1.1 403 Forbidden
Content-Length: 0
Connection: close

";
            let _ = reader.get_mut().write_all(head.as_bytes());
        });
        (url, worker)
    }

    #[test]
    fn a_refusal_is_left_to_the_caller_and_the_address_never_reaches_the_log() {
        let (url, worker) = refuse_once();
        let (result, logged) =
            log_capture::captured(|| UreqSubtitleFetcher::default().fetch(&url, &[]));
        worker.join().expect("server thread");
        assert_eq!(result, Err(FetchError::Status { status: 403 }));
        assert!(
            logged.nothing_above(tracing::Level::DEBUG),
            "the caller decides what a refusal means and warns once: {logged:?}"
        );
        assert!(
            !logged.text.contains("private-path") && !logged.text.contains("token"),
            "only the host and a fingerprint may be logged: {logged:?}"
        );
    }
}
