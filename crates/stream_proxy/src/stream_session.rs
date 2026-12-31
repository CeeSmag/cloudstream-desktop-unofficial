//! What the proxy knows about one open stream.

use std::fmt;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use crate::dash_template::DashTemplate;
use crate::entry_kind::EntryKind;
use crate::header_policy::HeaderPolicy;
use crate::patience::Patience;
use crate::stream_spec::{ManifestHint, StreamSpec};
use crate::upstream::Upstream;
use crate::url_table::{Entry, UrlTable};

/// The number the stream's own playlist always has.
pub(crate) const FIRST_PLAYLIST_ID: usize = 0;

/// One stream the player was given: its secret token, its headers and the addresses its playlists
/// have named so far.
pub(crate) struct StreamSession {
    token: String,
    revoked: AtomicBool,
    patience: Patience,
    headers: HeaderPolicy,
    upstream: Option<Arc<dyn Upstream>>,
    table: Mutex<UrlTable>,
}

impl fmt::Debug for StreamSession {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("StreamSession")
            .field("token", &self.token)
            .field("revoked", &self.is_revoked())
            .field("custom_upstream", &self.upstream.is_some())
            .finish()
    }
}

impl StreamSession {
    /// Starts a session whose first address (number 0) is the stream's own manifest or playlist.
    /// `patience` is how long it waits for a lost connection once it has played.
    pub(crate) fn new(token: String, spec: &StreamSpec, patience: Duration) -> Self {
        let mut table = UrlTable::default();
        table.register(&spec.url, root_entry_kind(spec));
        Self {
            token,
            revoked: AtomicBool::new(false),
            patience: Patience::new(patience),
            headers: HeaderPolicy::new(spec),
            upstream: spec.upstream.clone(),
            table: Mutex::new(table),
        }
    }

    pub(crate) fn token(&self) -> &str {
        &self.token
    }

    pub(crate) fn headers(&self) -> &HeaderPolicy {
        &self.headers
    }

    /// Optional per-session upstream fetcher overriding the proxy's default HTTP client.
    pub(crate) fn upstream(&self) -> Option<&dyn Upstream> {
        self.upstream.as_deref()
    }

    /// True once the stream was closed or replaced; work in progress for it should stop.
    pub(crate) fn is_revoked(&self) -> bool {
        self.revoked.load(Ordering::SeqCst)
    }

    pub(crate) fn revoke(&self) {
        self.revoked.store(true, Ordering::SeqCst);
        self.patience.end();
    }

    /// Another stream took this one's place: it is still served, but waits for nobody any more.
    pub(crate) fn replaced(&self) {
        self.patience.end();
    }

    /// How the stream takes a lost connection.
    pub(crate) fn patience(&self) -> &Patience {
        &self.patience
    }

    /// Numbers an address the stream's playlists named; `None` when the stream has too many.
    pub(crate) fn register(&self, url: &str, kind: EntryKind) -> Option<usize> {
        self.table
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .register(url, kind)
    }

    /// The address with number `id`.
    pub(crate) fn entry(&self, id: usize) -> Option<Entry> {
        self.table
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(id)
            .cloned()
    }

    /// Numbers a DASH `SegmentTemplate` pattern; `None` when the table is full.
    pub(crate) fn register_template(&self, template: DashTemplate) -> Option<usize> {
        self.table
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .register_template(template)
    }

    /// Expands DASH template `id` with player-supplied arguments into a concrete upstream entry.
    pub(crate) fn expand_template(&self, id: usize, args: &[String]) -> Option<Entry> {
        let table = self.table.lock().unwrap_or_else(PoisonError::into_inner);
        let template = table.get_template(id)?;
        let url = template.expand(args)?;
        Some(Entry {
            url,
            kind: template.kind(),
        })
    }
}

pub(crate) fn root_entry_kind(spec: &StreamSpec) -> EntryKind {
    match spec.manifest_hint {
        ManifestHint::Dash => EntryKind::DashManifest,
        ManifestHint::Hls => EntryKind::Playlist,
        ManifestHint::Auto => {
            let path = spec.url.split(['?', '#']).next().unwrap_or_default();
            if path.to_ascii_lowercase().ends_with(".mpd") {
                EntryKind::DashManifest
            } else {
                EntryKind::Playlist
            }
        }
    }
}
