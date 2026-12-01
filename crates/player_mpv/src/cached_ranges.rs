//! The stretches of a stream mpv already holds, from its `demuxer-cache-state` property.
//!
//! On a source whose host sends the stream only from its start, a jump can land only inside these
//! stretches; anywhere else mpv would read everything before the target.

use player_api::TimeRange;

/// The `seekable-ranges` of mpv's `demuxer-cache-state` (given as JSON text), in milliseconds.
/// Empty for anything mpv did not say or said in another shape.
pub(crate) fn downloaded_ranges(cache_state_json: &str) -> Vec<TimeRange> {
    let Ok(state) = serde_json::from_str::<serde_json::Value>(cache_state_json) else {
        return Vec::new();
    };
    state
        .get("seekable-ranges")
        .and_then(serde_json::Value::as_array)
        .map(|ranges| ranges.iter().filter_map(time_range).collect())
        .unwrap_or_default()
}

fn time_range(range: &serde_json::Value) -> Option<TimeRange> {
    let seconds = |name: &str| {
        range
            .get(name)
            .and_then(serde_json::Value::as_f64)
            .filter(|value| value.is_finite() && *value >= 0.0)
    };
    let (start, end) = (seconds("start")?, seconds("end")?);
    (end >= start).then_some(TimeRange {
        start_ms: (start * 1000.0) as i64,
        end_ms: (end * 1000.0) as i64,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Shaped like mpv's own answer (`mpv --idle` with a file loaded).
    const CACHE_STATE: &str = r#"{"seekable-ranges":[{"start":0.0,"end":12.5},{"start":40.25,"end":61.0}],"bof-cached":true,"eof-cached":false,"fw-bytes":1048576,"cache-end":61.0,"reader-pts":3.2,"cache-duration":57.8}"#;

    #[test]
    fn downloaded_ranges_reads_every_stretch_in_milliseconds() {
        assert_eq!(
            downloaded_ranges(CACHE_STATE),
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
    }

    #[test]
    fn downloaded_ranges_is_empty_for_nothing_said_or_odd_shapes() {
        for odd in [
            "",
            "null",
            "{}",
            r#"{"seekable-ranges":[]}"#,
            r#"{"seekable-ranges":"x"}"#,
            r#"{"seekable-ranges":[{"start":5}]}"#,
            r#"{"seekable-ranges":[{"start":9,"end":2}]}"#,
            r#"{"seekable-ranges":[{"start":-1,"end":2}]}"#,
        ] {
            assert!(downloaded_ranges(odd).is_empty(), "{odd}");
        }
    }
}
