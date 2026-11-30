//! Rules for playing a live channel: no seek bar, no relative jumps (`docs/LIVE_TV.md`).

/// Where an arrow key or ±10 s should jump, or `None` when there is nowhere to go: a live
/// channel, or a stream whose length is not known yet (the jump used to land on 0 then).
pub(crate) fn relative_seek_target(
    base_ms: i64,
    delta_ms: i64,
    duration_ms: i64,
    is_live: bool,
) -> Option<i64> {
    if is_live || duration_ms <= 0 {
        return None;
    }
    Some(base_ms.saturating_add(delta_ms).clamp(0, duration_ms))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn relative_seek_target_film_moves_and_stays_inside() {
        assert_eq!(
            relative_seek_target(5_000, 10_000, 60_000, false),
            Some(15_000)
        );
        assert_eq!(relative_seek_target(5_000, -10_000, 60_000, false), Some(0));
        assert_eq!(
            relative_seek_target(55_000, 10_000, 60_000, false),
            Some(60_000)
        );
    }

    #[test]
    fn relative_seek_target_live_channel_returns_none() {
        assert_eq!(relative_seek_target(5_000, 10_000, 60_000, true), None);
    }

    #[test]
    fn relative_seek_target_unknown_length_returns_none() {
        assert_eq!(relative_seek_target(5_000, 10_000, 0, false), None);
        assert_eq!(relative_seek_target(5_000, -10_000, -1, false), None);
    }
}
