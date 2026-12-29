//! The words for moved subtitles, and reading the delay a viewer typed.
//!
//! The official app says "Use this if the subtitles are shown 300 ms too early"; here the text
//! says what the viewer gets ("Subtitles 300 ms later"), which needs no thinking about signs.

use player_api::SubtitleDelay;

const SECOND_MS: u64 = 1_000;
const MINUTE_MS: u64 = 60 * SECOND_MS;

/// The pop-up when a key would move subtitles that are off.
pub(crate) const NO_SUBTITLES_TEXT: &str = "No subtitles are on";

/// A file made for a film that runs faster or slower.
const STRETCHED_TEXT: &str = "at this film's speed";

/// "300 ms later", "1.5 s earlier" or "Normal".
pub(crate) fn delay_text(delay: SubtitleDelay) -> String {
    match moved(delay) {
        Some(text) => text,
        None => "Normal".to_owned(),
    }
}

/// "Subtitles 300 ms later" or "Normal subtitle timing".
pub(crate) fn delay_sentence(delay: SubtitleDelay) -> String {
    match moved(delay) {
        Some(text) => format!("Subtitles {text}"),
        None => "Normal subtitle timing".to_owned(),
    }
}

/// The name of a chosen subtitle, with the delay it is shown with when there is one.
pub(crate) fn label_with_delay(label: &str, delay: SubtitleDelay) -> String {
    match moved(delay) {
        Some(text) => format!("{label} ({text})"),
        None => label.to_owned(),
    }
}

/// The delay a viewer typed in milliseconds: "300", "-1500", "+40 ms". None when it is no number.
pub(crate) fn typed_delay(text: &str) -> Option<SubtitleDelay> {
    let text = text.trim().to_ascii_lowercase().replace('−', "-");
    let number = text.strip_suffix("ms").unwrap_or(&text).trim();
    number.parse().ok().map(SubtitleDelay::from_ms)
}

fn moved(delay: SubtitleDelay) -> Option<String> {
    let length = length_text(delay.ms().unsigned_abs());
    let moved = match delay.ms() {
        0 => None,
        1.. => Some(format!("{length} later")),
        _ => Some(format!("{length} earlier")),
    };
    if !delay.is_stretched() {
        return moved;
    }
    Some(moved.map_or(STRETCHED_TEXT.to_owned(), |moved| {
        format!("{moved}, {STRETCHED_TEXT}")
    }))
}

/// "300 ms", "1.25 s", "2 min 3.5 s".
fn length_text(ms: u64) -> String {
    let (minutes, rest) = (ms / MINUTE_MS, ms % MINUTE_MS);
    match (minutes, rest) {
        (0, 0..SECOND_MS) => format!("{ms} ms"),
        (0, _) => seconds_text(rest),
        (_, 0) => format!("{minutes} min"),
        _ => format!("{minutes} min {}", seconds_text(rest)),
    }
}

/// Seconds with as many decimals as they need: "1 s", "1.5 s", "0.125 s".
fn seconds_text(ms: u64) -> String {
    let text = format!("{}.{:03}", ms / SECOND_MS, ms % SECOND_MS);
    format!("{} s", text.trim_end_matches('0').trim_end_matches('.'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn delay_text_says_how_far_and_which_way() {
        for (ms, expected) in [
            (0, "Normal"),
            (300, "300 ms later"),
            (-50, "50 ms earlier"),
            (999, "999 ms later"),
            (1_000, "1 s later"),
            (-1_250, "1.25 s earlier"),
            (10_000, "10 s later"),
            (60_000, "1 min later"),
            (60_100, "1 min 0.1 s later"),
            (-123_500, "2 min 3.5 s earlier"),
            (i64::MAX, "60 min later"),
        ] {
            assert_eq!(delay_text(SubtitleDelay::from_ms(ms)), expected);
        }
    }

    #[test]
    fn delay_sentence_and_label_name_the_subtitles() {
        let none = SubtitleDelay::NONE;
        let later = SubtitleDelay::from_ms(300);
        assert_eq!(delay_sentence(none), "Normal subtitle timing");
        assert_eq!(delay_sentence(later), "Subtitles 300 ms later");
        assert_eq!(label_with_delay("English", none), "English");
        assert_eq!(label_with_delay("English", later), "English (300 ms later)");
    }

    #[test]
    fn a_stretched_file_is_never_called_normal() {
        let stretched = SubtitleDelay::NONE.at_speed(25.0 / 24.0);
        assert_eq!(delay_text(stretched), "at this film's speed");
        let earlier = stretched.with_ms(-1_500);
        assert_eq!(
            delay_sentence(earlier),
            "Subtitles 1.5 s earlier, at this film's speed"
        );
    }

    #[test]
    fn typed_delay_reads_signs_blanks_and_the_unit() {
        let typed = |text| typed_delay(text).map(SubtitleDelay::ms);
        assert_eq!(typed("300"), Some(300));
        assert_eq!(typed(" -1500 "), Some(-1_500));
        assert_eq!(typed("−40"), Some(-40), "a real minus sign");
        assert_eq!(typed("+40 MS"), Some(40));
        assert_eq!(typed("99999999999"), Some(SubtitleDelay::MAX_MS));
        for wrong in ["", "abc", "1.5", "- 5", "300 s", "ms"] {
            assert_eq!(typed(wrong), None, "{wrong}");
        }
    }
}
