/// Coarse playback state.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum PlaybackState {
    /// Nothing is loaded.
    #[default]
    Idle,
    /// A stream is opening.
    Loading,
    /// Playing.
    Playing,
    /// Paused.
    Paused,
    /// The stream reached its end.
    Ended,
    /// The stream could not be played; carries a readable reason.
    Failed(String),
}

/// A snapshot of the player.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PlaybackStatus {
    /// Current state.
    pub state: PlaybackState,
    /// Position in milliseconds.
    pub position_ms: i64,
    /// Stream length in milliseconds, 0 when unknown.
    pub duration_ms: i64,
    /// Whether the stream has a picture. `false` once loaded means audio only (for example an
    /// `.mp3` source), so the app should not keep showing the previous picture.
    pub has_video: bool,
    /// Furthest position in milliseconds loaded into the buffer.
    pub buffered_ms: i64,
    /// Whether the player is currently paused waiting for network buffer/cache.
    pub is_buffering: bool,
    /// Buffering progress percentage (0..100) until playback unpauses, if known.
    pub buffer_percent: Option<u32>,
    /// The stretches of the stream already downloaded, where a jump lands at once.
    pub downloaded: Vec<TimeRange>,
}

/// A stretch of a stream, in milliseconds from its start.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct TimeRange {
    /// Where it starts.
    pub start_ms: i64,
    /// Where it ends.
    pub end_ms: i64,
}

impl TimeRange {
    /// Whether `position_ms` lies within it (both ends included).
    pub fn contains(&self, position_ms: i64) -> bool {
        (self.start_ms..=self.end_ms).contains(&position_ms)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn time_range_contains_both_ends_and_nothing_outside() {
        let range = TimeRange {
            start_ms: 1_000,
            end_ms: 5_000,
        };
        assert!(range.contains(1_000) && range.contains(5_000) && range.contains(3_000));
        assert!(!range.contains(999) && !range.contains(5_001));
    }
}
