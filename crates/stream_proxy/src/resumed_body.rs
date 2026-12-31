//! The body of a host's answer that goes on where it broke off.
//!
//! The player's own reader does that too, but only while the host answers a request for the rest
//! at once: over a host that ignores ranges, or one that names no size, a piece that broke off is
//! a damaged piece, and the pictures in it cannot be decoded.

use std::io::{ErrorKind, Read};

use crate::origin_fetch::{Origin, OriginResponse};
use crate::patience::Failing;
use crate::url_parts::host_of;

/// The most that is read again to reach the place where the answer broke off, when the host sends
/// only whole files.
const MAX_READ_AGAIN: u64 = 32 * 1024 * 1024;

/// How much is thrown away at a time on the way there.
const SKIP_BYTES: usize = 64 * 1024;

/// Which bytes of a file an answer holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Part {
    first: u64,
    /// One past the last byte, when the host says.
    end: Option<u64>,
    /// The size of the whole file, when the host says.
    total: Option<u64>,
}

impl Part {
    /// `None` for an answer that is no file (an error page).
    fn of(response: &OriginResponse) -> Option<Self> {
        let length = response.header("content-length").and_then(number);
        match response.status {
            200 => Some(Self {
                first: 0,
                end: length,
                total: length,
            }),
            206 => Self::of_range(response.header("content-range")?),
            _ => None,
        }
    }

    /// Reads `bytes 5-9/20`; the size may be unknown (`*`).
    fn of_range(value: &str) -> Option<Self> {
        let (range, total) = value.trim().strip_prefix("bytes ")?.split_once('/')?;
        let (first, last) = range.split_once('-')?;
        Some(Self {
            first: number(first)?,
            end: number(last)?.checked_add(1),
            total: number(total),
        })
    }
}

fn number(text: &str) -> Option<u64> {
    text.trim().parse().ok()
}

/// Where the rest of an answer is asked for.
#[derive(Clone, Copy)]
pub(crate) struct Source<'a> {
    pub(crate) origin: Origin<'a>,
    pub(crate) url: &'a str,
    /// A piece a playlist names is always the same file. An address that is the stream itself may
    /// be a live one: without a size, its start sent again is something else.
    pub(crate) is_piece: bool,
}

/// Reads an answer to its end, however often it breaks off on the way.
pub(crate) struct ResumedBody<'a> {
    source: Source<'a>,
    part: Option<Part>,
    body: Box<dyn Read + Send>,
    /// How much of the part has been read.
    read: u64,
    /// The rest has been asked for since then, and not a byte of it came.
    failing: Option<Failing>,
}

impl<'a> ResumedBody<'a> {
    /// `already_read` is how much of the body was taken before.
    pub(crate) fn new(source: Source<'a>, response: OriginResponse, already_read: usize) -> Self {
        Self {
            source,
            part: Part::of(&response),
            body: response.body,
            read: already_read as u64,
            failing: None,
        }
    }

    fn is_cut_short(&self) -> bool {
        self.part
            .and_then(|part| Some(part.end? - part.first))
            .is_some_and(|length| self.read < length)
    }

    /// Asks for the rest; false when it cannot be had.
    fn resume(&mut self) -> bool {
        let Some(part) = self.part else {
            return false;
        };
        let patience = self.source.origin.patience;
        let host = host_of(self.source.url).unwrap_or_default();
        let from = part.first + self.read;
        let last = part.end.map(|end| (end - 1).to_string());
        let range = format!("bytes={from}-{}", last.unwrap_or_default());
        let failing = self.failing.get_or_insert_with(Failing::new);
        if failing.is_only_this_piece(patience) {
            patience.note_bad_piece(self.source.url, Some(&range));
            return false;
        }
        if !patience.wait(&host, failing) {
            return false;
        }
        tracing::debug!(%host, from, "an answer broke off; asking for the rest");
        let Ok(rest) = self.source.origin.fetch(self.source.url, Some(&range)) else {
            return false;
        };
        if let Some(failing) = &mut self.failing {
            failing.host_is_there();
        }
        self.take_rest(part, from, rest)
    }

    /// Goes on with `rest` when it holds the same file from byte `from` on.
    fn take_rest(&mut self, part: Part, from: u64, mut rest: OriginResponse) -> bool {
        let Some(offered) = Part::of(&rest) else {
            return false;
        };
        let is_same_file = match (part.total, offered.total) {
            (Some(ours), Some(theirs)) => ours == theirs,
            _ => offered.first == from || self.source.is_piece,
        };
        let is_near = from - offered.first.min(from) <= MAX_READ_AGAIN;
        if !is_same_file || !is_near || offered.first > from {
            return false;
        }
        let is_there = self.skip(&mut *rest.body, from - offered.first);
        self.body = rest.body;
        is_there
    }

    /// Throws `count` bytes away; false when they do not come or the stream was closed.
    fn skip(&self, body: &mut dyn Read, mut count: u64) -> bool {
        let mut scratch = vec![0u8; SKIP_BYTES.min(usize::try_from(count).unwrap_or(SKIP_BYTES))];
        while count > 0 && !self.source.origin.patience.has_ended() {
            let wanted = scratch
                .len()
                .min(usize::try_from(count).unwrap_or(SKIP_BYTES));
            match body.read(scratch.get_mut(..wanted).unwrap_or_default()) {
                Ok(0) => return false,
                Ok(got) => count -= got as u64,
                Err(error) if error.kind() == ErrorKind::Interrupted => {}
                Err(_) => return false,
            }
        }
        count == 0
    }
}

impl Read for ResumedBody<'_> {
    fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
        loop {
            match self.body.read(out) {
                Ok(0) if self.is_cut_short() && self.resume() => {}
                Ok(count) => {
                    self.read += count as u64;
                    if count > 0 {
                        self.failing = None;
                    }
                    return Ok(count);
                }
                Err(error) if error.kind() == ErrorKind::Interrupted => {}
                Err(error) => {
                    if !self.resume() {
                        return Err(error);
                    }
                }
            }
        }
    }
}

#[cfg(test)]
#[path = "resumed_body_tests.rs"]
mod tests;
