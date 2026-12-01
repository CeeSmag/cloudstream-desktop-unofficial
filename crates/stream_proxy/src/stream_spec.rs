/// What the proxy needs to open one stream on the player's behalf.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct StreamSpec {
    /// Address of the stream's master or media playlist.
    pub url: String,
    /// Headers the provider says the host needs, as (name, value) pairs.
    pub headers: Vec<(String, String)>,
    /// The referer the host expects; empty for none.
    pub referer: String,
}

/// Streams the player opens together: a video and the separate audio files it plays with. Each
/// is fetched with only its own headers.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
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
