//! Which lines of a subtitle say when people speak.

/// When one line of the subtitle shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Span {
    /// First moment, in milliseconds.
    pub start_ms: i64,
    /// The moment it is gone.
    pub end_ms: i64,
}

impl Span {
    /// The same line in a file that runs `speed` times as long.
    pub(crate) fn at_speed(self, speed: f64) -> Self {
        let stretched = |ms: i64| (ms as f64 * speed).round() as i64;
        Self {
            start_ms: stretched(self.start_ms),
            end_ms: stretched(self.end_ms),
        }
    }
}

/// A line that shows longer than this is not spoken all the while.
const LONGEST_LINE_MS: i64 = 8_000;
/// Lines that start this close together are one: two languages, or several speakers, at once.
const SAME_START_MS: i64 = 100;

/// The spans of the lines that are spoken, in time order. `lines` are start, end and text.
/// Sounds, songs and credits are left out: nobody speaks while they show, or not in time.
pub fn spoken_spans<'a>(lines: impl IntoIterator<Item = (i64, i64, &'a str)>) -> Vec<Span> {
    let mut spans: Vec<Span> = lines
        .into_iter()
        .filter(|(start, end, text)| end > start && is_spoken(text))
        .map(|(start_ms, end_ms, _)| Span {
            start_ms,
            end_ms: end_ms.min(start_ms.saturating_add(LONGEST_LINE_MS)),
        })
        .collect();
    spans.sort_by_key(|span| (span.start_ms, span.end_ms));
    let mut tidy: Vec<Span> = Vec::with_capacity(spans.len());
    for span in spans {
        match tidy.last_mut() {
            Some(last) if span.start_ms - last.start_ms < SAME_START_MS => {
                last.end_ms = last.end_ms.max(span.end_ms);
            }
            Some(last) => {
                last.end_ms = last.end_ms.min(span.start_ms);
                tidy.push(span);
            }
            None => tidy.push(span),
        }
    }
    tidy
}

/// Whether a line is something said, rather than `[a door closes]`, a song or who made the file.
fn is_spoken(text: &str) -> bool {
    let is_song = text.contains(['♪', '♫', '♬']) || text.starts_with('#');
    let lower = text.to_lowercase();
    let is_credit = ["www.", "http", ".com", ".net", ".org", "@"]
        .iter()
        .any(|mark| lower.contains(mark));
    !is_song && !is_credit && without_brackets(text).any(char::is_alphanumeric)
}

/// The characters outside round and square brackets, of any script.
fn without_brackets(text: &str) -> impl Iterator<Item = char> + '_ {
    let mut depth = 0_usize;
    text.chars().filter(move |letter| match letter {
        '[' | '(' | '（' | '［' | '【' => {
            depth += 1;
            false
        }
        ']' | ')' | '）' | '］' | '】' => {
            depth = depth.saturating_sub(1);
            false
        }
        _ => depth == 0,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spans(lines: &[(i64, i64, &str)]) -> Vec<(i64, i64)> {
        spoken_spans(lines.iter().copied())
            .iter()
            .map(|span| (span.start_ms, span.end_ms))
            .collect()
    }

    #[test]
    fn what_nobody_says_is_left_out() {
        for text in [
            "[door slams]",
            "(MUSIC PLAYING)",
            "♪ la la la ♪",
            "# a song #",
            "- [gasps] ...",
            "Subtitles by www.example.test",
            "...",
            "",
            "(موسيقى)",
            "[صوت الباب]",
        ] {
            assert!(!is_spoken(text), "{text}");
        }
    }

    #[test]
    fn what_people_say_is_kept_in_any_script() {
        for text in [
            "Where were you?",
            "[sighs] I don't know.",
            "ANNA (quietly): Wait.",
            "أين كنت؟",
            "\u{202B}(يتنهد) لا أعرف.\u{202C}",
            "- ١٢",
            "哪里",
        ] {
            assert!(is_spoken(text), "{text}");
        }
    }

    #[test]
    fn lines_come_out_in_order_and_do_not_overlap() {
        let lines = [
            (5_000, 7_000, "second"),
            (1_000, 6_000, "first"),
            (5_050, 7_500, "the same in another language"),
            (9_000, 9_000, "no time at all"),
            (20_000, 60_000, "a sign that stays"),
        ];
        assert_eq!(
            spans(&lines),
            [(1_000, 5_000), (5_000, 7_500), (20_000, 28_000)]
        );
    }

    #[test]
    fn times_at_the_edge_of_what_fits_do_not_overflow() {
        assert_eq!(spans(&[(i64::MAX - 5, i64::MAX, "late")]).len(), 1);
    }
}
