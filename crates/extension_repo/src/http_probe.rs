use std::io::Read;
use std::time::Duration;

use core_model::redact_url;

use crate::RepoError;

/// How long one probe may take; a host that is slower than this is not a good source anyway.
const PROBE_TIMEOUT: Duration = Duration::from_secs(8);
/// How much of the start of the file is read: enough to tell a video or playlist from a web page
/// and to read the track list at the start of a Matroska file. Only this much is read; the rest of the
/// body is never downloaded.
pub const PROBE_BYTES: u64 = 32 * 1024;
/// The range libmpv asks for on every request. The probe asks for exactly this, not for a small bounded
/// range: some hosts serve a bounded range and refuse an open-ended one (403), so a bounded probe would
/// call a source "working" that the player then cannot open.
const PLAYER_RANGE: &str = "bytes=0-";
/// Statuses with which hosts refuse a `Range` request (same set as `stream_proxy::origin_fetch`).
const RANGE_REFUSED: &[u16] = &[400, 403, 405, 416];

/// What a host answered when asked for the first bytes of a stream.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ProbeResponse {
    /// HTTP status code.
    pub status: u16,
    /// `Content-Type` header, empty when absent.
    pub content_type: String,
    /// The first bytes of the body.
    pub head: Vec<u8>,
    /// Size of the whole file in bytes, when the host said.
    pub total_bytes: Option<u64>,
    /// How the host answered the player's `Range: bytes=0-`.
    pub range: RangeAnswer,
    /// The host said `Accept-Ranges: bytes`.
    pub accepts_ranges: bool,
}

/// How a host answered a request for `Range: bytes=0-`: whether the player can jump into the file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RangeAnswer {
    /// `206`: the host serves parts of the file, so the player can jump anywhere in it.
    /// The default, so a probe that says nothing about ranges keeps a source seekable.
    #[default]
    Partial,
    /// The whole file from its start (`200`): the host ignored the range.
    Whole,
    /// The host refused the range (400/403/405/416); the answer is to a request without one.
    Refused,
}

impl RangeAnswer {
    /// The answer to a request that asked for a range: `206` is a part, anything else the file.
    pub fn of_status(status: u16) -> Self {
        if status == 206 {
            Self::Partial
        } else {
            Self::Whole
        }
    }
}

/// True when an `Accept-Ranges` value names byte ranges.
pub fn names_byte_ranges(accept_ranges: &str) -> bool {
    accept_ranges
        .split(',')
        .any(|unit| unit.trim().eq_ignore_ascii_case("bytes"))
}

/// Asks a server for the start of a file without downloading it.
pub trait HttpProbe: Send + Sync {
    /// Requests the first bytes of `url` with the given extra headers.
    fn probe(&self, url: &str, headers: &[(String, String)]) -> Result<ProbeResponse, RepoError>;
}

/// `HttpProbe` backed by `ureq`; error statuses are returned, not raised.
pub struct UreqProbe {
    agent: ureq::Agent,
    ipv4_agent: ureq::Agent,
}

impl Default for UreqProbe {
    fn default() -> Self {
        let build = |family: ureq::config::IpFamily| -> ureq::Agent {
            ureq::Agent::config_builder()
                .ip_family(family)
                .timeout_global(Some(PROBE_TIMEOUT))
                .http_status_as_error(false)
                .build()
                .into()
        };
        Self {
            agent: build(ureq::config::IpFamily::Any),
            ipv4_agent: build(ureq::config::IpFamily::Ipv4Only),
        }
    }
}

impl HttpProbe for UreqProbe {
    #[tracing::instrument(level = "debug", skip_all, fields(url = %redact_url(url)))]
    fn probe(&self, url: &str, headers: &[(String, String)]) -> Result<ProbeResponse, RepoError> {
        let answer = self.probe_with_agent(&self.agent, url, headers)?;
        if answer.status == 403 && is_dns_hostname(url) {
            tracing::debug!("the host returned 403; retrying probe over IPv4");
            if let Ok(ipv4_answer) = self.probe_with_agent(&self.ipv4_agent, url, headers) {
                if ipv4_answer.status != 403 {
                    return Ok(ipv4_answer);
                }
            }
        }
        Ok(answer)
    }
}

impl UreqProbe {
    fn probe_with_agent(
        &self,
        agent: &ureq::Agent,
        url: &str,
        headers: &[(String, String)],
    ) -> Result<ProbeResponse, RepoError> {
        let first = Self::probe_once(agent, url, headers, true)?;
        if RANGE_REFUSED.contains(&first.status) {
            tracing::debug!(
                status = first.status,
                "the host refused the range; probing without Range"
            );
            let second = Self::probe_once(agent, url, headers, false)?;
            return Ok(ProbeResponse {
                range: RangeAnswer::Refused,
                ..second
            });
        }
        Ok(first)
    }

    fn probe_once(
        agent: &ureq::Agent,
        url: &str,
        headers: &[(String, String)],
        with_range: bool,
    ) -> Result<ProbeResponse, RepoError> {
        // Stream addresses carry signatures and tokens; the error is logged and shown as the
        // source's "broken" reason, so it names the address only by host and fingerprint.
        let fail = |reason: String| RepoError::Download {
            url: redact_url(url),
            reason,
        };
        let mut request = agent.get(url);
        if with_range {
            request = request.header("Range", PLAYER_RANGE);
        }
        for (name, value) in headers {
            request = request.header(name.as_str(), value.as_str());
        }
        let response = request.call().map_err(|error| fail(error.to_string()))?;
        read_answer(response).map_err(|error| fail(error.to_string()))
    }
}

/// True when `url` targets a DNS hostname (not a literal IPv4/IPv6 address), so retrying with
/// `IpFamily::Ipv4Only` can meaningfully choose a different IP family.
pub(crate) fn is_dns_hostname(url: &str) -> bool {
    let Some(after_scheme) = url.split("://").nth(1) else {
        return false;
    };
    let authority = after_scheme
        .split(['/', '?', '#'])
        .next()
        .unwrap_or_default();
    let host_port = authority.rsplit('@').next().unwrap_or(authority);
    if host_port.starts_with('[') {
        return false;
    }
    let host = host_port.split(':').next().unwrap_or_default();
    !host.is_empty() && host.parse::<std::net::IpAddr>().is_err()
}

/// The status, the headers that matter and the first bytes of an answer; the rest is never read.
fn read_answer(response: ureq::http::Response<ureq::Body>) -> std::io::Result<ProbeResponse> {
    let status = response.status().as_u16();
    let header = |name: &str| {
        response
            .headers()
            .get(name)
            .and_then(|value| value.to_str().ok())
            .map(str::to_owned)
    };
    let content_type = header("content-type").unwrap_or_default();
    let accepts_ranges = header("accept-ranges").is_some_and(|value| names_byte_ranges(&value));
    let total_bytes = total_size(
        status,
        header("content-range").as_deref(),
        header("content-length").as_deref(),
    );
    let mut head = Vec::new();
    response
        .into_body()
        .into_reader()
        .take(PROBE_BYTES)
        .read_to_end(&mut head)?;
    Ok(ProbeResponse {
        status,
        content_type,
        head,
        total_bytes,
        range: RangeAnswer::of_status(status),
        accepts_ranges,
    })
}

/// The size of the whole file: from `Content-Range: bytes 0-1023/1234` for a partial answer, from
/// `Content-Length` when the host sent the file from the start.
fn total_size(
    status: u16,
    content_range: Option<&str>,
    content_length: Option<&str>,
) -> Option<u64> {
    match status {
        206 => content_range?.rsplit('/').next()?.trim().parse().ok(),
        200 => content_length?.trim().parse().ok(),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use std::io::{Read, Write as _};
    use std::net::TcpListener;
    use std::sync::{Arc, Mutex};

    use super::*;

    /// Serves one canned HTTP response on a local port and returns the URL.
    fn serve_once(response: &'static str) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let port = listener.local_addr().expect("address").port();
        std::thread::spawn(move || {
            if let Ok((mut stream, _)) = listener.accept() {
                let mut buffer = [0_u8; 1024];
                let _ = stream.read(&mut buffer);
                let _ = stream.write_all(response.as_bytes());
            }
        });
        format!("http://127.0.0.1:{port}/video.mp4")
    }

    /// Serves responses in order for Range-refuse then retry.
    fn serve_scripted(replies: Vec<&'static str>) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let port = listener.local_addr().expect("address").port();
        let queue = Arc::new(Mutex::new(replies));
        std::thread::spawn(move || loop {
            let Ok((mut stream, _)) = listener.accept() else {
                break;
            };
            let mut buffer = [0_u8; 2048];
            let _ = stream.read(&mut buffer);
            let next = {
                let mut q = queue.lock().expect("lock");
                if q.is_empty() {
                    break;
                }
                q.remove(0)
            };
            let _ = stream.write_all(next.as_bytes());
        });
        format!("http://127.0.0.1:{port}/video.mp4")
    }

    /// Serves `reply` to every request and records the request head of the last one.
    fn serve_recording(reply: &'static str) -> (String, Arc<Mutex<String>>) {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let port = listener.local_addr().expect("address").port();
        let seen = Arc::new(Mutex::new(String::new()));
        let record = Arc::clone(&seen);
        std::thread::spawn(move || {
            while let Ok((mut stream, _)) = listener.accept() {
                let mut buffer = [0_u8; 2048];
                let read = stream.read(&mut buffer).unwrap_or(0);
                *record.lock().expect("lock") =
                    String::from_utf8_lossy(&buffer[..read]).into_owned();
                let _ = stream.write_all(reply.as_bytes());
            }
        });
        (format!("http://127.0.0.1:{port}/video.mp4"), seen)
    }

    /// A host like the gdflix workers: a bounded range is served, anything else is refused with 403.
    fn serve_bounded_ranges_only() -> String {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let port = listener.local_addr().expect("address").port();
        std::thread::spawn(move || {
            while let Ok((mut stream, _)) = listener.accept() {
                let mut buffer = [0_u8; 2048];
                let read = stream.read(&mut buffer).unwrap_or(0);
                let head = String::from_utf8_lossy(&buffer[..read]).to_ascii_lowercase();
                let bounded = head
                    .lines()
                    .find_map(|line| line.strip_prefix("range: bytes="))
                    .is_some_and(|range| {
                        range
                            .trim()
                            .split('-')
                            .nth(1)
                            .is_some_and(|end| !end.is_empty())
                    });
                let reply = if bounded {
                    "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes 0-3/100\r\nContent-Length: 4\r\nConnection: close\r\n\r\nabcd"
                } else {
                    "HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                };
                let _ = stream.write_all(reply.as_bytes());
            }
        });
        format!("http://127.0.0.1:{port}/video.mp4")
    }

    #[test]
    fn the_probe_asks_for_the_start_exactly_as_the_player_does() {
        let (url, seen) = serve_recording(
            "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes 0-3/100\r\nContent-Length: 4\r\nConnection: close\r\n\r\nabcd",
        );
        UreqProbe::default().probe(&url, &[]).expect("answers");
        let head = seen.lock().expect("lock").to_ascii_lowercase();
        assert!(
            head.contains("range: bytes=0-\r\n"),
            "libmpv's open-ended range: {head}"
        );
    }

    #[test]
    fn a_host_that_serves_only_bounded_ranges_is_not_reported_as_working() {
        let url = serve_bounded_ranges_only();
        let response = UreqProbe::default().probe(&url, &[]).expect("answers");
        assert_eq!(
            response.status, 403,
            "the player's request is refused, so is the probe's"
        );
    }

    #[test]
    fn only_the_start_of_a_long_body_is_read() {
        // The host would send far more than the probe wants; the answer says so and the probe stops early.
        let body: &'static str = Box::leak(
            format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                PROBE_BYTES * 4,
                "x".repeat(usize::try_from(PROBE_BYTES * 4).expect("fits"))
            )
            .into_boxed_str(),
        );
        let url = serve_once(body);
        let response = UreqProbe::default().probe(&url, &[]).expect("answers");
        assert_eq!(response.head.len() as u64, PROBE_BYTES);
        assert_eq!(response.total_bytes, Some(PROBE_BYTES * 4));
    }

    #[test]
    fn reads_status_type_and_the_start_of_the_body() {
        let url = serve_once(
            "HTTP/1.1 206 Partial Content\r\nContent-Type: video/mp4\r\nContent-Length: 4\r\nConnection: close\r\n\r\nabcd",
        );
        let response = UreqProbe::default().probe(&url, &[]).expect("answers");
        assert_eq!(response.status, 206);
        assert_eq!(response.content_type, "video/mp4");
        assert_eq!(response.head, b"abcd");
    }

    #[test]
    fn the_size_of_the_whole_file_comes_from_the_content_range() {
        let url = serve_once(
            "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes 0-3/1500000000\r\nContent-Length: 4\r\nConnection: close\r\n\r\nabcd",
        );
        let response = UreqProbe::default().probe(&url, &[]).expect("answers");
        assert_eq!(response.total_bytes, Some(1_500_000_000));
    }

    #[test]
    fn total_size_reads_ranges_and_lengths_and_ignores_the_rest() {
        assert_eq!(total_size(206, Some("bytes 0-1023/5000"), None), Some(5000));
        assert_eq!(total_size(206, Some("bytes 0-1023/*"), None), None);
        assert_eq!(total_size(200, None, Some("42")), Some(42));
        assert_eq!(total_size(404, None, Some("42")), None);
        assert_eq!(total_size(206, None, Some("4")), None);
    }

    #[test]
    fn error_statuses_are_returned_not_raised() {
        // 404 is not a Range-refuse code, so there is no second request.
        let url =
            serve_once("HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
        let response = UreqProbe::default().probe(&url, &[]).expect("answers");
        assert_eq!(response.status, 404);
    }

    #[test]
    fn range_refuse_retries_without_range_and_keeps_the_second_answer() {
        let url = serve_scripted(vec![
            "HTTP/1.1 416 Range Not Satisfiable\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
            "HTTP/1.1 200 OK\r\nContent-Type: video/mp4\r\nContent-Length: 4\r\nConnection: close\r\n\r\nabcd",
        ]);
        let response = UreqProbe::default().probe(&url, &[]).expect("answers");
        assert_eq!(response.status, 200);
        assert_eq!(response.head, b"abcd");
    }

    /// Stream addresses carry signatures and tokens (`?sign=…`): only the host and a fingerprint
    /// may reach the log, also when the host refuses the range and the probe asks again.
    #[test]
    fn the_stream_address_never_reaches_the_log() {
        let url = serve_scripted(vec![
            "HTTP/1.1 416 Range Not Satisfiable\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
            "HTTP/1.1 200 OK\r\nContent-Length: 4\r\nConnection: close\r\n\r\nabcd",
        ]) + "?sign=secret-token";
        let (response, logged) = log_capture::captured(|| UreqProbe::default().probe(&url, &[]));
        assert_eq!(response.expect("answers").status, 200);
        assert!(
            logged.text.contains("probing without Range"),
            "the span is logged with its event: {logged:?}"
        );
        assert!(
            !logged.text.contains("secret-token") && !logged.text.contains("video.mp4"),
            "only the host and a fingerprint: {logged:?}"
        );
    }

    /// The error ends up in the source's "broken" reason, which is logged and shown.
    #[test]
    fn a_failed_probe_names_the_address_only_by_host_and_fingerprint() {
        let url = "http://127.0.0.1:1/private-path/video.mp4?sign=secret-token";
        let error = UreqProbe::default()
            .probe(url, &[])
            .expect_err("nothing listens")
            .to_string();
        assert!(
            !error.contains("secret-token") && !error.contains("private-path"),
            "{error}"
        );
        assert!(error.contains("127.0.0.1"), "the host stays: {error}");
    }

    /// Whether the player can jump into the file follows from how the host answered the range.
    #[test]
    fn a_partial_answer_is_recorded_as_partial() {
        let url = serve_once(
            "HTTP/1.1 206 Partial Content
Content-Range: bytes 0-3/100
Content-Length: 4
Connection: close

abcd",
        );
        let response = UreqProbe::default().probe(&url, &[]).expect("answers");
        assert_eq!(response.range, RangeAnswer::Partial);
    }

    #[test]
    fn a_whole_file_sent_for_a_range_is_recorded_as_whole() {
        let url = serve_once(
            "HTTP/1.1 200 OK
Content-Length: 4
Connection: close

abcd",
        );
        let response = UreqProbe::default().probe(&url, &[]).expect("answers");
        assert_eq!(response.range, RangeAnswer::Whole);
        assert!(!response.accepts_ranges);
    }

    #[test]
    fn a_host_that_says_it_accepts_ranges_is_recorded() {
        let url = serve_once(
            "HTTP/1.1 200 OK
Accept-Ranges: Bytes
Content-Length: 4
Connection: close

abcd",
        );
        let response = UreqProbe::default().probe(&url, &[]).expect("answers");
        assert!(response.accepts_ranges);
    }

    #[test]
    fn a_refused_range_is_recorded_as_refused_with_the_second_answer() {
        let url = serve_scripted(vec![
            "HTTP/1.1 416 Range Not Satisfiable
Content-Length: 0
Connection: close

",
            "HTTP/1.1 200 OK
Content-Length: 4
Connection: close

abcd",
        ]);
        let response = UreqProbe::default().probe(&url, &[]).expect("answers");
        assert_eq!(response.status, 200);
        assert_eq!(response.range, RangeAnswer::Refused);
    }

    #[test]
    fn names_byte_ranges_reads_the_header_value() {
        assert!(names_byte_ranges("bytes"));
        assert!(names_byte_ranges(" Bytes , other"));
        assert!(!names_byte_ranges("none"));
        assert!(!names_byte_ranges(""));
    }

    #[test]
    fn an_unreachable_host_is_an_error() {
        let result = UreqProbe::default().probe("http://127.0.0.1:1/none", &[]);
        assert!(result.is_err());
    }

    #[test]
    fn dns_hostname_check_excludes_ip_literals() {
        assert!(is_dns_hostname("https://cdn.example.test/seg.ts"));
        assert!(is_dns_hostname("https://cdn.example.test:8443/seg.ts"));
        assert!(!is_dns_hostname("http://127.0.0.1:8080/video.mp4"));
        assert!(!is_dns_hostname("http://[::1]:8080/video.mp4"));
        assert!(!is_dns_hostname("not-a-url"));
    }
}
