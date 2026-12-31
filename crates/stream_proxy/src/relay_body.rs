//! Passes an answer from the stream's host on to the player, piece by piece.

use std::io::{ErrorKind, Read, Write};
use std::time::{Duration, Instant};

use crate::entry_kind::EntryKind;
use crate::http_response::write_head;
use crate::origin_fetch::OriginResponse;
use crate::resumed_body::{ResumedBody, Source};
use crate::stream_session::StreamSession;

/// How much is copied at a time.
const CHUNK_BYTES: usize = 64 * 1024;

/// The longest one answer may take to pass on. A piece of a stream is a few seconds of video; one
/// that takes longer than this has stalled, and the player asks again. A stream that is one file is
/// read for as long as it plays: cut there, a host that sends only whole files could not go on.
const PIECE_DEADLINE: Duration = Duration::from_secs(180);

/// What is being relayed and for whom.
pub(crate) struct RelayJob<'a> {
    pub(crate) session: &'a StreamSession,
    /// Where the rest comes from when the answer breaks off.
    pub(crate) source: Source<'a>,
    pub(crate) kind: EntryKind,
    /// Answer a `HEAD` request: the head only.
    pub(crate) head_only: bool,
}

/// The headers worth passing on. The content type is the proxy's own for pieces: hosts disguise
/// them as pages or pictures on purpose.
fn relay_headers(response: &OriginResponse, kind: EntryKind) -> Vec<(&'static str, String)> {
    let content_type = match (kind, response.header("content-type")) {
        (EntryKind::Playlist, Some(own)) => own,
        _ => kind.content_type(),
    };
    let mut headers = vec![("Content-Type", content_type.to_owned())];
    for (name, wanted) in [
        ("Content-Length", "content-length"),
        ("Content-Range", "content-range"),
        ("Accept-Ranges", "accept-ranges"),
    ] {
        if let Some(value) = response.header(wanted) {
            headers.push((name, value.to_owned()));
        }
    }
    headers
}

/// Copies `body` to `out` until it ends, the stream is revoked or `deadline` passes. A body that
/// breaks off for good ends the answer; the player sees a short answer and asks again.
fn copy_body(
    out: &mut impl Write,
    body: &mut dyn Read,
    session: &StreamSession,
    deadline: Option<Duration>,
) -> std::io::Result<()> {
    let mut chunk = vec![0u8; CHUNK_BYTES];
    let started = Instant::now();
    let is_late = || deadline.is_some_and(|deadline| started.elapsed() >= deadline);
    while !session.is_revoked() && !is_late() {
        let count = match body.read(&mut chunk) {
            Ok(0) => return Ok(()),
            Ok(count) => count,
            Err(error) if error.kind() == ErrorKind::Interrupted => continue,
            Err(error) => {
                log_broken_off(session, &error);
                return Ok(());
            }
        };
        out.write_all(chunk.get(..count).unwrap_or_default())?;
    }
    tracing::debug!("a piece was cut short: the stream was closed or the piece took too long");
    Ok(())
}

fn log_broken_off(session: &StreamSession, error: &std::io::Error) {
    if session.patience().is_known_to_be_lost() {
        tracing::debug!(%error, "a piece of the lost stream stays short");
    } else {
        tracing::warn!(%error, "the stream's host stopped sending in the middle of a piece");
    }
}

/// Whether passing this on means that the stream plays: a key or a file's head does not.
fn is_media(status: u16, kind: EntryKind) -> bool {
    (200..300).contains(&status) && !matches!(kind, EntryKind::Key | EntryKind::Init)
}

/// Writes the head of `response` and then its body, preceded by `prefix` (bytes already taken
/// from the body to look at them).
pub(crate) fn relay(
    out: &mut impl Write,
    job: &RelayJob<'_>,
    response: OriginResponse,
    prefix: &[u8],
) -> std::io::Result<()> {
    write_head(out, response.status, &relay_headers(&response, job.kind))?;
    if job.head_only {
        return Ok(());
    }
    out.write_all(prefix)?;
    if is_media(response.status, job.kind) {
        job.session.patience().note_played();
    }
    let deadline = job.source.is_piece.then_some(PIECE_DEADLINE);
    let mut body = ResumedBody::new(job.source, response, prefix.len());
    copy_body(out, &mut body, job.session, deadline)
}

#[cfg(test)]
mod tests {
    use std::io::{Cursor, Error, ErrorKind};
    use std::sync::Arc;

    use super::*;
    use crate::stream_spec::StreamSpec;

    fn session() -> Arc<StreamSession> {
        let spec = StreamSpec {
            url: "https://h.test/p.m3u8".to_owned(),
            ..StreamSpec::default()
        };
        Arc::new(StreamSession::new(
            "ab".to_owned(),
            &spec,
            Duration::from_secs(30),
        ))
    }

    /// A body that never ends and revokes the stream when it is read for the third time.
    struct RevokedOnThirdRead {
        session: Arc<StreamSession>,
        reads: usize,
    }

    impl Read for RevokedOnThirdRead {
        fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
            self.reads += 1;
            if self.reads == 3 {
                self.session.revoke();
            }
            out[0] = b'x';
            Ok(1)
        }
    }

    #[test]
    fn copy_body_stops_at_the_next_chunk_once_the_stream_is_revoked() {
        let session = session();
        let mut body = RevokedOnThirdRead {
            session: Arc::clone(&session),
            reads: 0,
        };
        let mut sink = Vec::new();
        copy_body(&mut sink, &mut body, &session, None).expect("a cut answer is not an error");
        assert_eq!(body.reads, 3, "no read after the revoke");
        assert_eq!(sink, b"xxx");
    }

    #[test]
    fn copy_body_a_revoked_stream_sends_nothing() {
        let session = session();
        session.revoke();
        let mut sink = Vec::new();
        copy_body(
            &mut sink,
            &mut Cursor::new(b"data".to_vec()),
            &session,
            None,
        )
        .expect("no error");
        assert!(sink.is_empty());
    }

    #[test]
    fn copy_body_a_host_that_breaks_off_ends_the_answer_with_what_came() {
        struct BreaksOff(bool);
        impl Read for BreaksOff {
            fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
                if std::mem::replace(&mut self.0, true) {
                    return Err(Error::new(ErrorKind::ConnectionReset, "reset"));
                }
                out[..3].copy_from_slice(b"abc");
                Ok(3)
            }
        }
        let mut sink = Vec::new();
        copy_body(&mut sink, &mut BreaksOff(false), &session(), None).expect("no error");
        assert_eq!(sink, b"abc");
    }

    #[test]
    fn copy_body_a_player_that_went_away_is_an_error_for_the_caller_to_log() {
        struct Closed;
        impl Write for Closed {
            fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
                Err(Error::new(ErrorKind::BrokenPipe, "closed"))
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }
        let result = copy_body(
            &mut Closed,
            &mut Cursor::new(b"data".to_vec()),
            &session(),
            None,
        );
        assert_eq!(result.expect_err("fails").kind(), ErrorKind::BrokenPipe);
    }

    #[test]
    fn copy_body_a_read_interrupted_by_a_signal_is_tried_again() {
        /// Sends "first", is interrupted once, then sends "second" and ends.
        struct Interrupted(u8);
        impl Read for Interrupted {
            fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
                self.0 += 1;
                let piece: &[u8] = match self.0 {
                    1 => b"first",
                    2 => return Err(Error::from(ErrorKind::Interrupted)),
                    3 => b"second",
                    _ => b"",
                };
                out[..piece.len()].copy_from_slice(piece);
                Ok(piece.len())
            }
        }
        let mut sink = Vec::new();
        copy_body(&mut sink, &mut Interrupted(0), &session(), None).expect("no error");
        assert_eq!(
            sink, b"firstsecond",
            "an interrupted read is not the end of the piece"
        );
    }
}
