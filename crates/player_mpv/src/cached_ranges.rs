//! What mpv already holds of a stream, from its `demuxer-cache-state` property.
//!
//! On a source whose host sends the stream only from its start, a jump can land only inside the
//! stretches mpv holds; anywhere else it would read everything before the target.

use player_api::TimeRange;

/// What `demuxer-cache-state` says; empty for anything mpv did not say or said in another shape.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) struct CacheState {
    /// The stretches already downloaded.
    pub(crate) downloaded: Vec<TimeRange>,
    /// How far mpv has read, in milliseconds.
    pub(crate) read_to_ms: i64,
    /// mpv has read the stream to its end.
    pub(crate) is_at_end: bool,
}

/// Reads mpv's `demuxer-cache-state` (given as JSON text).
pub(crate) fn read_cache_state(json: &str) -> CacheState {
    let Ok(state) = serde_json::from_str::<serde_json::Value>(json) else {
        return CacheState::default();
    };
    let is_set = |name: &str| state.get(name).and_then(serde_json::Value::as_bool) == Some(true);
    CacheState {
        downloaded: state
            .get("seekable-ranges")
            .and_then(serde_json::Value::as_array)
            .map(|ranges| ranges.iter().filter_map(time_range).collect())
            .unwrap_or_default(),
        read_to_ms: milliseconds(&state, "cache-end").unwrap_or(0),
        is_at_end: is_set("eof") || is_set("eof-cached"),
    }
}

fn milliseconds(of: &serde_json::Value, name: &str) -> Option<i64> {
    of.get(name)
        .and_then(serde_json::Value::as_f64)
        .filter(|seconds| seconds.is_finite() && *seconds >= 0.0)
        .map(|seconds| (seconds * 1000.0) as i64)
}

fn time_range(range: &serde_json::Value) -> Option<TimeRange> {
    let start_ms = milliseconds(range, "start")?;
    let end_ms = milliseconds(range, "end")?;
    (end_ms >= start_ms).then_some(TimeRange { start_ms, end_ms })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Shaped like mpv's own answer (`mpv --idle` with a file loaded).
    const CACHE_STATE: &str = r#"{"seekable-ranges":[{"start":0.0,"end":12.5},{"start":40.25,"end":61.0}],"bof-cached":true,"eof-cached":false,"fw-bytes":1048576,"cache-end":61.0,"reader-pts":3.2,"cache-duration":57.8,"eof":false}"#;

    #[test]
    fn read_cache_state_gives_every_stretch_in_milliseconds() {
        let state = read_cache_state(CACHE_STATE);
        assert_eq!(
            state.downloaded,
            [
                TimeRange {
                    start_ms: 0,
                    end_ms: 12_500
                },
                TimeRange {
                    start_ms: 40_250,
                    end_ms: 61_000
                }
            ]
        );
        assert_eq!((state.read_to_ms, state.is_at_end), (61_000, false));
    }

    #[test]
    fn read_cache_state_tells_when_the_stream_was_read_to_its_end() {
        for ended in [r#"{"eof":true}"#, r#"{"eof":false,"eof-cached":true}"#] {
            assert!(read_cache_state(ended).is_at_end, "{ended}");
        }
    }

    #[test]
    fn read_cache_state_is_empty_for_nothing_said_or_odd_shapes() {
        for odd in [
            "",
            "null",
            "{}",
            r#"{"seekable-ranges":[]}"#,
            r#"{"seekable-ranges":"x","cache-end":"x","eof":1}"#,
            r#"{"seekable-ranges":[{"start":5}]}"#,
            r#"{"seekable-ranges":[{"start":9,"end":2}]}"#,
            r#"{"seekable-ranges":[{"start":-1,"end":2}],"cache-end":-4}"#,
        ] {
            assert_eq!(read_cache_state(odd), CacheState::default(), "{odd}");
        }
    }
}
