//! Decides what to do with one request from the player.

use std::io::Write;
use std::sync::Arc;

use crate::entry_kind::EntryKind;
use crate::http_request::HttpRequest;
use crate::http_response::write_message;
use crate::origin_fetch::{Origin, OriginResponse};
use crate::playlist_response::{
    answer_dash, answer_playlist, looks_like_dash, looks_like_playlist, sniff, PlaylistJob,
};
use crate::proxy_url::{parse_path, ProxiedRoute};
use crate::relay_body::{relay, RelayJob};
use crate::resumed_body::Source;
use crate::session_registry::SessionRegistry;
use crate::stream_session::StreamSession;
use crate::upstream::Upstream;
use crate::url_parts::host_of;
use crate::url_table::Entry;

/// Why a request is not served, and what the player is told.
struct Refusal {
    status: u16,
    message: &'static str,
}

/// A request that passed the checks: which stream, which address, what was asked of it.
struct Target {
    session: Arc<StreamSession>,
    entry: Entry,
    range: Option<String>,
    head_only: bool,
}

/// Answers the player's requests from the open streams.
pub(crate) struct Handler {
    registry: Arc<SessionRegistry>,
    upstream: Arc<dyn Upstream>,
    port: u16,
}

impl Handler {
    pub(crate) fn new(
        registry: Arc<SessionRegistry>,
        upstream: Arc<dyn Upstream>,
        port: u16,
    ) -> Self {
        Self {
            registry,
            upstream,
            port,
        }
    }

    /// Writes the answer to `request`.
    pub(crate) fn serve(&self, request: &HttpRequest, out: &mut impl Write) -> std::io::Result<()> {
        tracing::debug!(
            method = %request.method,
            // The number only: the path also holds the stream's access token.
            id = ?parse_path(&request.target).map(|path| path.id()),
            range = ?request.header("range"),
            "a request to the stream proxy"
        );
        match self.target_of(request) {
            Ok(target) => self.answer(&target, out),
            Err(refusal) => {
                tracing::debug!(status = refusal.status, "the request is refused");
                write_message(out, refusal.status, refusal.message)
            }
        }
    }

    /// Only this PC's own name for the proxy is served: a web page cannot reach it through a name
    /// that points at it (DNS rebinding).
    fn is_own_host(&self, host: Option<&str>) -> bool {
        let port = self.port;
        host.is_some_and(|host| {
            host == format!("127.0.0.1:{port}") || host == format!("localhost:{port}")
        })
    }

    fn target_of(&self, request: &HttpRequest) -> Result<Target, Refusal> {
        let refuse = |status, message| Refusal { status, message };
        if request.method != "GET" && request.method != "HEAD" {
            return Err(refuse(405, "Only GET and HEAD are served."));
        }
        if !self.is_own_host(request.header("host")) {
            return Err(refuse(403, "Not served under this name."));
        }
        let path = parse_path(&request.target).ok_or(refuse(404, "No such address."))?;
        let session = self
            .registry
            .lookup(&path.token)
            .ok_or(refuse(410, "This stream is no longer open."))?;
        let entry = match path.route {
            ProxiedRoute::Static { id } => session.entry(id),
            ProxiedRoute::Template { id, ref args } => session.expand_template(id, args),
        }
        .ok_or(refuse(404, "No such address."))?;
        Ok(Target {
            session,
            entry,
            range: request.header("range").map(str::to_owned),
            head_only: request.method == "HEAD",
        })
    }

    /// How the target's stream asks its hosts.
    fn origin<'a>(&'a self, target: &'a Target) -> Origin<'a> {
        Origin {
            upstream: target.session.upstream().unwrap_or(&*self.upstream),
            headers: target.session.headers(),
            patience: target.session.patience(),
        }
    }

    /// Asks the stream's host; a failure is logged (host only, never the whole address).
    fn fetch_logged(&self, target: &Target, range: Option<&str>) -> Option<OriginResponse> {
        match self.origin(target).fetch(&target.entry.url, range) {
            Ok(response) => {
                tracing::debug!(
                    status = response.status,
                    kind = ?target.entry.kind,
                    "the stream's host answered"
                );
                Some(response)
            }
            Err(error) => {
                let host = host_of(&target.entry.url).unwrap_or_default();
                if target.session.patience().is_known_to_be_lost() {
                    tracing::debug!(%error, %host, "the lost stream's host did not answer");
                } else {
                    tracing::warn!(%error, %host, "the stream's host did not answer");
                }
                None
            }
        }
    }

    fn answer(&self, target: &Target, out: &mut impl Write) -> std::io::Result<()> {
        let patience = target.session.patience();
        if patience.has_given_up() {
            return write_message(out, 502, "The connection to the stream's host is lost.");
        }
        let manifest = matches!(
            target.entry.kind,
            EntryKind::Playlist | EntryKind::DashManifest
        );
        if !manifest && patience.is_bad_piece(&target.entry.url, target.range.as_deref()) {
            return write_message(out, 502, "The stream's host does not give this piece.");
        }
        // A playlist or manifest is always read whole, whatever the player asks: the player asks
        // for `bytes=0-` on every request, and what it needs is that range of the *rewritten* text.
        let range = if manifest {
            None
        } else {
            target.range.as_deref()
        };
        let Some(response) = self.fetch_logged(target, range) else {
            return write_message(out, 502, "The stream's host did not answer.");
        };
        if target.session.is_revoked() {
            return write_message(out, 410, "This stream is no longer open.");
        }
        if manifest && (200..300).contains(&response.status) {
            return self.answer_playlist_entry(target, response, out);
        }
        relay(out, &self.relay_job(target), response, &[])
    }

    /// An address that should be an HLS playlist or DASH manifest. One that turns out to be
    /// something else (a plain file) is passed on as it is, ranges included.
    fn answer_playlist_entry(
        &self,
        target: &Target,
        mut response: OriginResponse,
        out: &mut impl Write,
    ) -> std::io::Result<()> {
        let Ok(first) = sniff(&mut response) else {
            return write_message(out, 502, "The stream's host stopped answering.");
        };
        let job = PlaylistJob {
            session: &target.session,
            port: self.port,
            head_only: target.head_only,
            range: target.range.as_deref(),
        };
        if looks_like_playlist(&first) {
            return answer_playlist(out, &job, response, first);
        }
        if looks_like_dash(&first) {
            return answer_dash(out, &job, response, first);
        }
        tracing::debug!("the address is neither HLS nor DASH; passing it on as it is");
        let Some(range) = target.range.as_deref() else {
            return relay(out, &self.relay_job(target), response, &first);
        };
        drop(response);
        match self.fetch_logged(target, Some(range)) {
            Some(ranged) => relay(out, &self.relay_job(target), ranged, &[]),
            None => write_message(out, 502, "The stream's host did not answer."),
        }
    }

    fn relay_job<'a>(&'a self, target: &'a Target) -> RelayJob<'a> {
        let kind = target.entry.kind;
        RelayJob {
            session: &target.session,
            source: Source {
                origin: self.origin(target),
                url: &target.entry.url,
                is_piece: !matches!(kind, EntryKind::Playlist | EntryKind::DashManifest),
            },
            kind,
            head_only: target.head_only,
        }
    }
}
