//! "Find a setting": which rows of Settings a search shows.

/// Whether every word of `query` is somewhere in `text`, whatever the case. A search of spaces
/// only finds everything.
pub(crate) fn matches(query: &str, text: &str) -> bool {
    let text = text.to_lowercase();
    query
        .to_lowercase()
        .split_whitespace()
        .all(|word| text.contains(word))
}

#[cfg(test)]
mod tests {
    use super::matches;

    const ROW: &str = "Video buffer Memory for the video that plays cache size ram";

    #[test]
    fn matches_needs_every_word_in_any_order_and_case() {
        assert!(matches("buffer", ROW));
        assert!(matches("CACHE video", ROW));
        assert!(matches("buf", ROW), "a word still being typed");
        assert!(!matches("video subtitles", ROW));
    }

    #[test]
    fn matches_finds_everything_for_an_empty_search() {
        assert!(matches("", ROW));
        assert!(matches("   ", ROW));
    }

    #[test]
    fn matches_ignores_case_outside_ascii() {
        assert!(matches("ÉPISODE", "épisode suivant"));
    }
}
