use std::fmt;
use std::sync::Arc;

use crate::upstream::Upstream;

/// Hint about the root manifest format so the proxy exposes the matching file extension (`.mpd`
/// for DASH, `.m3u8` for HLS). Content sniffing still confirms the actual bytes served.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ManifestHint {
    /// Infer from the URL extension (`.mpd` -> Dash, otherwise HLS/auto).
    #[default]
    Auto,
    /// HLS playlist (`.m3u8`).
    Hls,
    /// MPEG-DASH manifest (`.mpd`).
    Dash,
}

/// What the proxy needs to open one stream on the player's behalf.
#[derive(Clone, Default)]
pub struct StreamSpec {
    /// Address of the stream's master or media playlist / manifest.
    pub url: String,
    /// Headers the provider says the host needs, as (name, value) pairs.
    pub headers: Vec<(String, String)>,
    /// The referer the host expects; empty for none.
    pub referer: String,
    /// Optional per-session upstream fetcher (e.g. a plugin's video interceptor); `None` uses the
    /// proxy's default HTTP client.
    pub upstream: Option<Arc<dyn Upstream>>,
    /// Expected manifest format for the entry URL extension.
    pub manifest_hint: ManifestHint,
}

impl fmt::Debug for StreamSpec {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("StreamSpec")
            .field("url", &self.url)
            .field("headers", &self.headers)
            .field("referer", &self.referer)
            .field("custom_upstream", &self.upstream.is_some())
            .finish()
    }
}

/// Streams the player opens together: a video and the separate audio files it plays with. Each
/// is fetched with only its own headers.
#[derive(Debug, Clone, Default)]
pub struct StreamGroupSpec {
    /// The video (or the only stream).
    pub main: StreamSpec,
    /// Separate files opened with it, such as audio tracks.
    pub extras: Vec<StreamSpec>,
}

/// The addresses the player opens instead of a group's own.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProxiedGroup {
    /// Instead of [`StreamGroupSpec::main`].
    pub main: String,
    /// Instead of each of [`StreamGroupSpec::extras`], in the same order.
    pub extras: Vec<String>,
}
