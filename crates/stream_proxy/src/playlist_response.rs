//! Answers a request for a playlist: reads it whole, rewrites it, and answers the player's range
//! over the rewritten text.

use std::io::{Read, Write};

use crate::byte_range::{answer_range, RangeAnswer};
use crate::dash_rewrite::{rewrite_mpd, DashRegistrar};
use crate::dash_template::DashTemplate;
use crate::entry_kind::EntryKind;
use crate::hls_rewrite::rewrite_playlist;
use crate::http_response::{write_head, write_message};
use crate::origin_fetch::OriginResponse;
use crate::proxy_url::proxied_url;
use crate::stream_session::StreamSession;

/// How much is read before deciding whether the answer is a playlist.
const SNIFF_BYTES: u64 = 1024;

/// A playlist longer than this is not a playlist (a full-day live stream is a few hundred KB).
pub(crate) const MAX_PLAYLIST_BYTES: u64 = 8 * 1024 * 1024;

/// Where an answered playlist's addresses are registered, and what was asked of it.
pub(crate) struct PlaylistJob<'a> {
    pub(crate) session: &'a StreamSession,
    pub(crate) port: u16,
    pub(crate) head_only: bool,
    /// The player's `Range` header. The player asks for `bytes=0-` on every request, playlists
    /// included, and the answer must be a range of the *rewritten* text.
    pub(crate) range: Option<&'a str>,
}

/// True when the bytes start like an HLS playlist (after a byte order mark and spaces).
pub(crate) fn looks_like_playlist(prefix: &[u8]) -> bool {
    trimmed_after_bom(prefix).is_some_and(|rest| rest.starts_with(b"#EXTM3U"))
}

/// True when the bytes start like a DASH MPD XML document (`<?xml` or `<MPD`).
pub(crate) fn looks_like_dash(prefix: &[u8]) -> bool {
    let Some(rest) = trimmed_after_bom(prefix) else {
        return false;
    };
    let head = String::from_utf8_lossy(rest.get(..rest.len().min(64)).unwrap_or_default())
        .to_ascii_lowercase();
    head.starts_with("<?xml") || head.starts_with("<mpd")
}

fn trimmed_after_bom(prefix: &[u8]) -> Option<&[u8]> {
    let text = prefix.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(prefix);
    let start = text.iter().position(|byte| !byte.is_ascii_whitespace())?;
    text.get(start..)
}

fn read_up_to(body: &mut dyn Read, limit: u64) -> std::io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    body.take(limit).read_to_end(&mut bytes)?;
    Ok(bytes)
}

/// The first bytes of an answer, enough to tell whether it is a playlist.
pub(crate) fn sniff(response: &mut OriginResponse) -> std::io::Result<Vec<u8>> {
    read_up_to(&mut *response.body, SNIFF_BYTES)
}

/// Answers with the playlist rewritten to point at the proxy. `first` is what `sniff` took from
/// the body; the rest is read here.
pub(crate) fn answer_playlist(
    out: &mut impl Write,
    job: &PlaylistJob<'_>,
    mut response: OriginResponse,
    first: Vec<u8>,
) -> std::io::Result<()> {
    let mut bytes = first;
    match read_up_to(&mut *response.body, MAX_PLAYLIST_BYTES) {
        Ok(rest) if (rest.len() as u64) < MAX_PLAYLIST_BYTES => bytes.extend(rest),
        _ => return write_message(out, 502, "The stream's playlist could not be read."),
    }
    let text = String::from_utf8_lossy(&bytes);
    let mut register = |url: &str, kind: EntryKind| {
        let id = job.session.register(url, kind)?;
        Some(proxied_url(
            job.port,
            job.session.token(),
            id,
            kind.extension(url),
        ))
    };
    match rewrite_playlist(&text, &response.final_url, &mut register) {
        Ok(rewritten) => {
            if rewritten.contains("#EXT-X-ENDLIST") {
                job.session.patience().note_recorded();
            }
            send_range_of(out, job, rewritten.as_bytes(), EntryKind::Playlist)
        }
        Err(error) => {
            tracing::warn!(%error, "a playlist of the stream could not be used");
            write_message(out, 502, "The stream's playlist could not be used.")
        }
    }
}

struct SessionDashRegistrar<'a> {
    session: &'a StreamSession,
    port: u16,
}

impl DashRegistrar for SessionDashRegistrar<'_> {
    fn register_static(&mut self, url: &str, kind: EntryKind) -> Option<String> {
        let id = self.session.register(url, kind)?;
        Some(proxied_url(
            self.port,
            self.session.token(),
            id,
            kind.extension(url),
        ))
    }

    fn register_template(&mut self, template: DashTemplate) -> Option<String> {
        let id = self.session.register_template(template.clone())?;
        Some(template.proxy_url(self.port, self.session.token(), id))
    }
}

/// Answers with a DASH MPD manifest rewritten to point at the proxy. Live/dynamic MPDs are
/// re-fetched and re-rewritten on every refresh (`Cache-Control: no-store`).
pub(crate) fn answer_dash(
    out: &mut impl Write,
    job: &PlaylistJob<'_>,
    mut response: OriginResponse,
    first: Vec<u8>,
) -> std::io::Result<()> {
    let mut bytes = first;
    match read_up_to(&mut *response.body, MAX_PLAYLIST_BYTES) {
        Ok(rest) if (rest.len() as u64) < MAX_PLAYLIST_BYTES => bytes.extend(rest),
        _ => return write_message(out, 502, "The stream's manifest could not be read."),
    }
    let text = String::from_utf8_lossy(&bytes);
    let mut registrar = SessionDashRegistrar {
        session: job.session,
        port: job.port,
    };
    match rewrite_mpd(&text, &response.final_url, &mut registrar) {
        Ok(rewritten) => {
            if !rewritten.contains("type=\"dynamic\"") {
                job.session.patience().note_recorded();
            }
            send_range_of(out, job, rewritten.as_bytes(), EntryKind::DashManifest)
        }
        Err(error) => {
            tracing::warn!(%error, "a DASH manifest of the stream could not be used");
            write_message(out, 502, "The stream's manifest could not be used.")
        }
    }
}

/// Writes the rewritten playlist or manifest, or the part of it the player asked for.
fn send_range_of(
    out: &mut impl Write,
    job: &PlaylistJob<'_>,
    playlist: &[u8],
    kind: EntryKind,
) -> std::io::Result<()> {
    let total = playlist.len();
    let content_type = kind.content_type().to_owned();
    let mut headers = vec![
        ("Content-Type", content_type),
        ("Cache-Control", "no-store".to_owned()),
    ];
    let (status, body) = match answer_range(job.range, total) {
        RangeAnswer::Whole => (200, playlist),
        RangeAnswer::Partial { start, end } => {
            headers.push(("Content-Range", format!("bytes {start}-{end}/{total}")));
            (206, playlist.get(start..=end).unwrap_or_default())
        }
        RangeAnswer::Unsatisfiable => {
            headers.push(("Content-Range", format!("bytes */{total}")));
            return write_head(out, 416, &headers);
        }
    };
    headers.push(("Content-Length", body.len().to_string()));
    write_head(out, status, &headers)?;
    if job.head_only {
        return Ok(());
    }
    out.write_all(body)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn looks_like_playlist_accepts_the_header_after_a_mark_and_spaces() {
        assert!(looks_like_playlist(b"#EXTM3U\n#EXT-X-VERSION:3"));
        assert!(looks_like_playlist(b"\xEF\xBB\xBF\r\n  #EXTM3U"));
    }

    #[test]
    fn looks_like_playlist_refuses_pages_files_and_nothing() {
        assert!(!looks_like_playlist(b"<html>"));
        assert!(!looks_like_playlist(b"\x00\x00\x00\x18ftypmp42"));
        assert!(!looks_like_playlist(b""));
        assert!(!looks_like_playlist(b"   "));
        assert!(!looks_like_playlist(b"EXTM3U"));
    }
}
