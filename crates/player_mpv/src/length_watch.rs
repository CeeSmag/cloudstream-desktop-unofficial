//! Tells a stream's length from a number that only grows.
//!
//! For a stream that does not say how long it is (a live one, some files), mpv's `duration` is the
//! latest moment it has read. Such a number must never be taken for a film of a few seconds.

use crate::cached_ranges::CacheState;

/// A length that lies this far past what was read was not made up from it.
const PAST_WHAT_WAS_READ_MS: i64 = 15_000;
/// Growing by more than this shows that the number follows the reading.
const GROWTH_MS: i64 = 2_000;

/// Follows the length of the open stream.
#[derive(Debug, Default)]
pub(crate) struct LengthWatch {
    stream: Option<u64>,
    first_ms: i64,
    is_growing: bool,
    is_known: bool,
}

impl LengthWatch {
    /// Takes one reading of the stream `open`; returns whether `length_ms` is its whole length.
    /// Once known it stays known for that stream.
    pub(crate) fn is_known(
        &mut self,
        open: Option<u64>,
        length_ms: i64,
        cache: &CacheState,
    ) -> bool {
        if self.stream != open {
            *self = Self {
                stream: open,
                ..Self::default()
            };
        }
        if length_ms <= 0 {
            return false;
        }
        if self.first_ms == 0 {
            self.first_ms = length_ms;
        }
        self.is_growing |= length_ms - self.first_ms > GROWTH_MS;
        let is_past_reading = length_ms - cache.read_to_ms > PAST_WHAT_WAS_READ_MS;
        self.is_known |= cache.is_at_end || (is_past_reading && !self.is_growing);
        self.is_known
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(to_ms: i64) -> CacheState {
        CacheState {
            read_to_ms: to_ms,
            ..CacheState::default()
        }
    }

    fn at_end(to_ms: i64) -> CacheState {
        CacheState {
            is_at_end: true,
            ..read(to_ms)
        }
    }

    #[test]
    fn a_length_far_past_what_was_read_is_known_at_once_and_stays_known() {
        let mut watch = LengthWatch::default();
        assert!(!watch.is_known(Some(1), 0, &read(0)), "nothing said yet");
        assert!(watch.is_known(Some(1), 5_400_000, &read(8_000)));
        assert!(watch.is_known(Some(1), 5_400_000, &read(5_399_000)));
    }

    #[test]
    fn a_short_stream_is_known_once_it_was_read_to_its_end() {
        let mut watch = LengthWatch::default();
        assert!(!watch.is_known(Some(1), 22_000, &read(9_000)));
        assert!(watch.is_known(Some(1), 22_000, &at_end(22_000)));
    }

    #[test]
    fn a_length_that_follows_the_reading_is_never_known() {
        let mut watch = LengthWatch::default();
        for second in 1..600 {
            let now = second * 1_000;
            assert!(!watch.is_known(Some(1), now, &read(now - 500)), "{second}");
        }
        // The viewer goes back: far less is read there, but the number is still not the length.
        assert!(!watch.is_known(Some(1), 600_000, &read(20_000)));
        assert!(watch.is_known(Some(1), 700_000, &at_end(700_000)));
    }

    #[test]
    fn the_next_stream_starts_unknown() {
        let mut watch = LengthWatch::default();
        assert!(watch.is_known(Some(1), 5_400_000, &read(0)));
        assert!(!watch.is_known(Some(2), 9_000, &read(8_000)));
        assert!(!watch.is_known(None, 0, &read(0)));
        assert!(watch.is_known(Some(1), 5_400_000, &read(0)));
    }
}
