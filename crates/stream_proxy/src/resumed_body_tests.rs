use std::io::Cursor;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use super::*;
use crate::fake_upstream::{answer, failure, FakeUpstream};
use crate::header_policy::HeaderPolicy;
use crate::patience::Patience;
use crate::stream_spec::StreamSpec;
use crate::upstream::{HopResponse, UpstreamError};

const URL: &str = "https://cdn.test/v/seg1.ts";
const FILE: &[u8] = b"0123456789abcdefghij";

/// A body that sends `sent` and then fails, or just ends.
struct BreaksOff {
    sent: Cursor<Vec<u8>>,
    is_reset: bool,
}

impl Read for BreaksOff {
    fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
        match self.sent.read(out)? {
            0 if self.is_reset => Err(std::io::Error::new(ErrorKind::ConnectionReset, "reset")),
            count => Ok(count),
        }
    }
}

fn breaking(
    status: u16,
    headers: &[(&str, &str)],
    sent: &[u8],
    is_reset: bool,
) -> Result<HopResponse, UpstreamError> {
    Ok(HopResponse {
        body: Box::new(BreaksOff {
            sent: Cursor::new(sent.to_vec()),
            is_reset,
        }),
        ..answer(status, headers, b"")?
    })
}

/// The first byte of a `bytes=5-9` or `bytes=5-` range.
fn first_of(range: &str) -> usize {
    let digits = range.trim_start_matches("bytes=").split('-').next();
    digits
        .and_then(|digits| digits.parse().ok())
        .expect("a range")
}

/// The part of [`FILE`] a host that knows ranges answers with.
fn part_from(first: usize) -> Result<HopResponse, UpstreamError> {
    let span = format!("bytes {first}-{}/{}", FILE.len() - 1, FILE.len());
    answer(206, &[("Content-Range", &span)], &FILE[first..])
}

struct Asked {
    outcome: std::io::Result<Vec<u8>>,
    ranges: Vec<Option<String>>,
}

/// Reads the first answer of `upstream` to its end, as `is_piece` of a stream that has played.
fn read_all(upstream: &FakeUpstream, is_piece: bool) -> Asked {
    let headers = HeaderPolicy::new(&StreamSpec::default());
    let patience = Patience::new(Duration::from_secs(5));
    let origin = Origin {
        upstream,
        headers: &headers,
        patience: &patience,
    };
    let response = origin.fetch(URL, None).expect("the first answer");
    patience.note_played();
    let source = Source {
        origin,
        url: URL,
        is_piece,
    };
    let mut bytes = Vec::new();
    let outcome = ResumedBody::new(source, response, 0).read_to_end(&mut bytes);
    Asked {
        outcome: outcome.map(|_| bytes),
        ranges: upstream.hops().into_iter().map(|hop| hop.range).collect(),
    }
}

const SIZE: (&str, &str) = ("Content-Length", "20");

#[test]
fn read_an_answer_that_is_reset_goes_on_with_the_rest_of_the_file() {
    let upstream = FakeUpstream::new(|hop| match &hop.range {
        None => breaking(200, &[SIZE], &FILE[..7], true),
        Some(range) => part_from(first_of(range)),
    });
    let asked = read_all(&upstream, true);
    assert_eq!(asked.outcome.expect("whole"), FILE);
    assert_eq!(asked.ranges, [None, Some("bytes=7-19".to_owned())]);
}

#[test]
fn read_an_answer_that_ends_before_its_size_is_completed_too() {
    let upstream = FakeUpstream::new(|hop| match &hop.range {
        None => breaking(200, &[SIZE], &FILE[..12], false),
        Some(range) => part_from(first_of(range)),
    });
    assert_eq!(read_all(&upstream, true).outcome.expect("whole"), FILE);
}

#[test]
fn read_a_host_that_sends_only_whole_files_is_read_again_up_to_the_break() {
    let upstream = FakeUpstream::new(|hop| match &hop.range {
        None => breaking(200, &[SIZE], &FILE[..7], true),
        Some(_) => answer(200, &[SIZE], FILE),
    });
    assert_eq!(read_all(&upstream, true).outcome.expect("whole"), FILE);
}

#[test]
fn read_a_piece_without_a_size_is_read_again_but_a_whole_stream_without_one_is_not() {
    let host = || {
        FakeUpstream::new(|hop| match &hop.range {
            None => breaking(200, &[], &FILE[..7], true),
            Some(_) => answer(200, &[], FILE),
        })
    };
    assert_eq!(read_all(&host(), true).outcome.expect("whole"), FILE);
    assert!(
        read_all(&host(), false).outcome.is_err(),
        "a live stream sent from now on is not the rest of what was read"
    );
}

#[test]
fn read_a_file_of_another_size_or_an_error_page_is_not_taken_for_the_rest() {
    let other_size = FakeUpstream::new(|hop| match &hop.range {
        None => breaking(200, &[SIZE], &FILE[..7], true),
        Some(_) => answer(206, &[("Content-Range", "bytes 7-9/10")], b"xyz"),
    });
    assert!(read_all(&other_size, true).outcome.is_err());
    let gone = FakeUpstream::new(|hop| match &hop.range {
        None => breaking(200, &[SIZE], &FILE[..7], true),
        Some(_) => answer(404, &[], b"not here"),
    });
    assert!(read_all(&gone, true).outcome.is_err());
}

#[test]
fn read_a_host_that_gives_nothing_more_is_asked_a_limited_number_of_times() {
    let upstream = FakeUpstream::new(|hop| match &hop.range {
        None => breaking(200, &[SIZE], &FILE[..7], true),
        Some(_) => breaking(206, &[("Content-Range", "bytes 7-19/20")], b"", true),
    });
    let asked = read_all(&upstream, true);
    assert!(asked.outcome.is_err());
    assert!(asked.ranges.len() <= MAX_TRIES + 1, "{:?}", asked.ranges);
}

#[test]
fn read_the_rest_is_asked_for_until_the_connection_is_back() {
    let is_back = Arc::new(AtomicBool::new(false));
    let host_is_back = Arc::clone(&is_back);
    let upstream = FakeUpstream::new(move |hop| match &hop.range {
        None => breaking(200, &[SIZE], &FILE[..7], true),
        Some(_) if !host_is_back.load(Ordering::SeqCst) => failure(),
        Some(range) => part_from(first_of(range)),
    });
    let back = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(600));
        is_back.store(true, Ordering::SeqCst);
    });
    let asked = read_all(&upstream, true);
    back.join().expect("finished");
    assert_eq!(asked.outcome.expect("whole"), FILE);
    assert!(asked.ranges.len() > 3, "{:?}", asked.ranges);
}

#[test]
fn read_an_error_page_that_breaks_off_is_left_as_it_is() {
    let upstream = FakeUpstream::new(|_| breaking(403, &[("Content-Length", "9")], b"no", false));
    let asked = read_all(&upstream, true);
    assert_eq!(asked.outcome.expect("what came"), b"no");
    assert_eq!(asked.ranges.len(), 1);
}

#[test]
fn of_range_reads_what_hosts_send_and_nothing_else() {
    let part = |first, end, total| Some(Part { first, end, total });
    assert_eq!(Part::of_range("bytes 5-9/20"), part(5, Some(10), Some(20)));
    assert_eq!(Part::of_range("bytes 5-9/*"), part(5, Some(10), None));
    for wrong in ["bytes */20", "5-9/20", "bytes 5/20", "bytes a-9/20", ""] {
        assert_eq!(Part::of_range(wrong), None, "{wrong}");
    }
}
