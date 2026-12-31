//! How far the subtitles are moved against the video.

/// How much later than their own times the subtitles are shown, in milliseconds; below zero they
/// are shown earlier. Always within [`SubtitleDelay::MAX_MS`] either way.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
pub struct SubtitleDelay(i64);

impl SubtitleDelay {
    /// The subtitles at their own times.
    pub const NONE: Self = Self(0);

    /// The largest move either way: one hour. Enough for subtitles made for a film in two parts,
    /// and a slip of the finger while typing cannot ask the player for years.
    pub const MAX_MS: i64 = 60 * 60 * 1000;

    /// A delay of `ms`, or the largest one when `ms` is beyond it.
    #[must_use]
    pub fn from_ms(ms: i64) -> Self {
        Self(ms.clamp(-Self::MAX_MS, Self::MAX_MS))
    }

    /// The delay in milliseconds: above zero later, below zero earlier.
    #[must_use]
    pub const fn ms(self) -> i64 {
        self.0
    }

    /// This delay moved by `step_ms` (above zero later), stopping at the largest one.
    #[must_use]
    pub fn moved_by(self, step_ms: i64) -> Self {
        Self::from_ms(self.0.saturating_add(step_ms))
    }

    /// The delay that shows a line starting at `line_start_ms` in the subtitle file when the video
    /// is at `position_ms`.
    #[must_use]
    pub fn matching(line_start_ms: i64, position_ms: i64) -> Self {
        Self::from_ms(position_ms.saturating_sub(line_start_ms))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_add_up_and_come_back_to_none() {
        let later = SubtitleDelay::NONE.moved_by(100).moved_by(100);
        assert_eq!(later.ms(), 200);
        let earlier = later.moved_by(-1_000);
        assert_eq!(earlier.ms(), -800);
        assert_eq!(earlier.moved_by(800), SubtitleDelay::NONE);
    }

    #[test]
    fn nothing_goes_past_the_largest_delay_either_way() {
        let largest = SubtitleDelay::from_ms(SubtitleDelay::MAX_MS);
        assert_eq!(largest.ms(), SubtitleDelay::MAX_MS);
        assert_eq!(largest.moved_by(1), largest);
        assert_eq!(SubtitleDelay::from_ms(i64::MAX), largest);
        assert_eq!(largest.moved_by(i64::MAX), largest);
        let smallest = SubtitleDelay::from_ms(i64::MIN);
        assert_eq!(smallest.ms(), -SubtitleDelay::MAX_MS);
        assert_eq!(smallest.moved_by(i64::MIN), smallest);
    }

    #[test]
    fn a_line_heard_after_its_time_needs_a_delay_and_one_heard_before_it_the_opposite() {
        assert_eq!(SubtitleDelay::matching(10_000, 12_300).ms(), 2_300);
        assert_eq!(SubtitleDelay::matching(12_300, 10_000).ms(), -2_300);
        assert_eq!(
            SubtitleDelay::matching(i64::MIN, i64::MAX).ms(),
            SubtitleDelay::MAX_MS
        );
    }
}
