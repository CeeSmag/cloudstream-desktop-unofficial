//! How far the subtitles are moved against the video.

/// How much later than their own times the subtitles are shown, in milliseconds; below zero they
/// are shown earlier. Always within [`SubtitleDelay::MAX_MS`] either way.
///
/// A file made for a film of another speed also has its times stretched: the line at `t` shows at
/// `t * speed + ms`. Every change of the delay keeps the speed; only [`SubtitleDelay::NONE`] and
/// [`SubtitleDelay::from_ms`] have none.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SubtitleDelay {
    ms: i64,
    /// The speed in millionths, exact to a hundredth of a second in a film of three hours.
    speed_millionths: u32,
}

impl Default for SubtitleDelay {
    fn default() -> Self {
        Self::NONE
    }
}

impl SubtitleDelay {
    /// The subtitles at their own times.
    pub const NONE: Self = Self {
        ms: 0,
        speed_millionths: Self::OWN_SPEED,
    };
    const OWN_SPEED: u32 = 1_000_000;

    /// The largest move either way: one hour. Enough for subtitles made for a film in two parts,
    /// and a slip of the finger while typing cannot ask the player for years.
    pub const MAX_MS: i64 = 60 * 60 * 1000;

    /// A delay of `ms`, or the largest one when `ms` is beyond it.
    #[must_use]
    pub fn from_ms(ms: i64) -> Self {
        Self::NONE.with_ms(ms)
    }

    /// The delay in milliseconds: above zero later, below zero earlier.
    #[must_use]
    pub const fn ms(self) -> i64 {
        self.ms
    }

    /// The same speed with a delay of `ms`, or the largest one when `ms` is beyond it.
    #[must_use]
    pub fn with_ms(self, ms: i64) -> Self {
        Self {
            ms: ms.clamp(-Self::MAX_MS, Self::MAX_MS),
            ..self
        }
    }

    /// The same delay for a file whose times are stretched by `speed`, which is kept between a half and two.
    /// What is no number is the file's own speed.
    #[must_use]
    pub fn at_speed(self, speed: f64) -> Self {
        let speed = if speed.is_nan() { 1.0 } else { speed };
        let millionths = speed.clamp(0.5, 2.0) * f64::from(Self::OWN_SPEED);
        Self {
            speed_millionths: millionths.round() as u32,
            ..self
        }
    }

    /// How much longer than in the file it takes from line to line; 1 for a file at its own speed.
    #[must_use]
    pub fn speed(self) -> f64 {
        f64::from(self.speed_millionths) / f64::from(Self::OWN_SPEED)
    }

    /// Whether the file's times are stretched.
    #[must_use]
    pub const fn is_stretched(self) -> bool {
        self.speed_millionths != Self::OWN_SPEED
    }

    /// This delay moved by `step_ms` (above zero later), stopping at the largest one.
    #[must_use]
    pub fn moved_by(self, step_ms: i64) -> Self {
        self.with_ms(self.ms.saturating_add(step_ms))
    }

    /// The delay that shows a line starting at `line_start_ms` in the subtitle file when the video
    /// is at `position_ms`.
    #[must_use]
    pub fn matching(self, line_start_ms: i64, position_ms: i64) -> Self {
        self.with_ms(position_ms.saturating_sub(self.stretched(line_start_ms)))
    }

    /// When a line that starts at `line_start_ms` in the subtitle file shows.
    #[must_use]
    pub fn shown_at(self, line_start_ms: i64) -> i64 {
        self.stretched(line_start_ms).saturating_add(self.ms)
    }

    fn stretched(self, file_ms: i64) -> i64 {
        if self.is_stretched() {
            (file_ms as f64 * self.speed()).round() as i64
        } else {
            file_ms
        }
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
        let matching = |line, position| SubtitleDelay::NONE.matching(line, position).ms();
        assert_eq!(matching(10_000, 12_300), 2_300);
        assert_eq!(matching(12_300, 10_000), -2_300);
        assert_eq!(matching(i64::MIN, i64::MAX), SubtitleDelay::MAX_MS);
    }

    #[test]
    fn a_stretched_file_keeps_its_speed_through_every_change_but_a_reset() {
        let stretched = SubtitleDelay::from_ms(500).at_speed(25.0 / 23.976);
        assert_eq!(stretched.ms(), 500);
        assert!(stretched.is_stretched());
        // Two hours of a film for 25 pictures a second, shown at 23.976.
        let shown_ms = stretched.shown_at(7_200_000);
        assert!((shown_ms - 7_508_008).abs() <= 5, "{shown_ms}");
        let matched = stretched.moved_by(-900).matching(7_200_000, 7_509_000);
        assert_eq!(matched.speed(), stretched.speed());
        assert_eq!(matched.shown_at(7_200_000), 7_509_000);
        assert!(!SubtitleDelay::from_ms(500).is_stretched());
        assert_ne!(stretched.with_ms(0), SubtitleDelay::NONE);
        assert_eq!(stretched.at_speed(1.0), SubtitleDelay::from_ms(500));
    }

    #[test]
    fn a_senseless_speed_stays_within_bounds() {
        for speed in [
            f64::NEG_INFINITY,
            -1.0,
            0.0,
            0.1,
            9.0,
            f64::INFINITY,
            f64::NAN,
        ] {
            let kept = SubtitleDelay::NONE.at_speed(speed).speed();
            assert!((0.5..=2.0).contains(&kept), "{speed}: {kept}");
        }
        let stretched = SubtitleDelay::from_ms(500).at_speed(1.04);
        assert_eq!(
            stretched.at_speed(f64::NAN),
            SubtitleDelay::from_ms(500),
            "the file's own speed"
        );
    }
}
