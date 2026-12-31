/// An external subtitle file to attach to playback.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SubtitleSource {
    /// Subtitle file URL.
    pub url: String,
    /// Language label shown in the player.
    pub language: String,
}

/// A separate audio file to play with a video-only stream.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct AudioSource {
    /// Audio file URL.
    pub url: String,
    /// HTTP headers to open it, as (name, value) pairs; the stream's own headers are not added.
    pub headers: Vec<(String, String)>,
}

/// The languages of `subtitles` with how many files each has, for log lines: `Arabic=4, English=12`.
pub fn describe_languages(subtitles: &[SubtitleSource]) -> String {
    let mut counts: std::collections::BTreeMap<&str, usize> = std::collections::BTreeMap::new();
    for subtitle in subtitles {
        let language = if subtitle.language.is_empty() {
            "unknown"
        } else {
            subtitle.language.as_str()
        };
        *counts.entry(language).or_default() += 1;
    }
    counts
        .iter()
        .map(|(language, count)| format!("{language}={count}"))
        .collect::<Vec<_>>()
        .join(", ")
}

/// What kind of stream an address is, as far as the provider said.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum StreamKind {
    /// Not said.
    #[default]
    Unknown,
    /// A plain video or audio file.
    Video,
    /// An HLS playlist (`.m3u8`).
    Hls,
    /// A DASH manifest (`.mpd`).
    Dash,
}

/// How far the player may jump in a stream.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Seeking {
    /// Anywhere: the player asks the host for the part it needs. A host that ignores ranges is
    /// then read from its start up to that point (used to catch up a few minutes).
    #[default]
    Anywhere,
    /// Only within what is already downloaded: the host sends the stream only from its start, so
    /// a jump further would read everything before it.
    WithinDownloaded,
}

/// Everything a player needs to start one stream.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PlaybackRequest {
    /// Stream URL.
    pub url: String,
    /// What the provider says the stream is.
    pub kind: StreamKind,
    /// Title shown in the player window.
    pub title: String,
    /// Extra HTTP headers the stream host requires, as (name, value) pairs.
    pub headers: Vec<(String, String)>,
    /// Referer the stream host expects; empty for none.
    pub referer: String,
    /// External subtitles to attach.
    pub subtitles: Vec<SubtitleSource>,
    /// Position to resume from, in milliseconds.
    pub start_position_ms: i64,
    /// Normalized 32-character lowercase hex ClearKey CENC decryption key, if the stream is encrypted.
    pub clear_key: Option<String>,
    /// Separate audio files to add once the stream has loaded (the first one is selected).
    pub audio_files: Vec<AudioSource>,
    /// Opaque handle id of a provider video interceptor (`MainAPI.getVideoInterceptor`) that must
    /// relay this stream's HTTP requests through the local stream proxy.
    pub interceptor_id: Option<String>,
    /// How far the player may jump in this stream.
    pub seeking: Seeking,
    /// The stream that just broke off, opened once more: the audio and subtitles that were chosen
    /// for it and a pause stay as they are.
    pub is_reopened: bool,
}
