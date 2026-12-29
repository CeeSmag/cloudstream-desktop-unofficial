//! Moving the subtitles against the video (`sub-delay`), and stretching a file made for a film of
//! another speed (`sub-speed`): a line at `t` shows at `t * speed + delay`.
//!
//! mpv moves whatever the primary subtitle track is, a separate file or one inside the stream,
//! text or pictures, at once and also while paused. The option is in seconds, above zero later,
//! and keeps its value when another file is loaded; `app_services::subtitle_timing` decides how
//! long a delay lasts. Checked with the real libmpv in `subtitle_delay_live_tests.rs`.

use player_api::{PlayerError, SubtitleDelay};

use crate::mpv_api::MpvHandle;

/// Shows the subtitles with `delay` from now on.
pub(crate) fn apply_subtitle_delay(
    handle: &MpvHandle,
    delay: SubtitleDelay,
) -> Result<(), PlayerError> {
    handle.set_property("sub-speed", &format!("{:.6}", delay.speed()))?;
    handle.set_property("sub-delay", &seconds_text(delay))
}

/// The delay as mpv reads it: seconds, exact to the millisecond.
fn seconds_text(delay: SubtitleDelay) -> String {
    let sign = if delay.ms() < 0 { "-" } else { "" };
    let ms = delay.ms().unsigned_abs();
    format!("{sign}{}.{:03}", ms / 1000, ms % 1000)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seconds_text_keeps_every_millisecond_and_the_sign_below_a_second() {
        let text = |ms| seconds_text(SubtitleDelay::from_ms(ms));
        assert_eq!(text(0), "0.000");
        assert_eq!(text(300), "0.300");
        assert_eq!(text(-50), "-0.050");
        assert_eq!(text(-1_001), "-1.001");
        assert_eq!(text(SubtitleDelay::MAX_MS), "3600.000");
    }
}

#[cfg(test)]
#[path = "subtitle_delay_live_tests.rs"]
mod live_tests;
