//! The words download and streaming pages put around the name of a title: "Download", "Dual Audio",
//! "Hindi Dubbed", "Full Movie", qualities, sources, and the same in Arabic.

use crate::spelling::folded;
use crate::title_name::is_year;

/// Words that never are part of a name when they stand in front of one.
const BEFORE_NAME: [&str; 12] = [
    "download",
    "فيلم",
    "مسلسل",
    "انمي",
    "كرتون",
    "برنامج",
    "مشاهده",
    "تحميل",
    "وتحميل",
    "المسلسل",
    "الفيلم",
    "الانمي",
];
/// Words that end a name wherever they stand: a quality, a source, a translation.
const END_NAME: [&str; 47] = [
    "download",
    "4k",
    "8k",
    "uhd",
    "fhd",
    "hdr",
    "hdr10",
    "10bit",
    "webrip",
    "webdl",
    "bluray",
    "brrip",
    "bdrip",
    "bdremux",
    "hdrip",
    "dvdrip",
    "dvdscr",
    "hdtv",
    "hdtvrip",
    "camrip",
    "hdcam",
    "hqcam",
    "hdts",
    "hdtc",
    "predvd",
    "predvdrip",
    "x264",
    "x265",
    "h264",
    "h265",
    "hevc",
    "avc",
    "xvid",
    "esub",
    "esubs",
    "msub",
    "msubs",
    "dualaudio",
    "multiaudio",
    "dubbed",
    "subbed",
    "episodes",
    "مترجم",
    "مترجمه",
    "مدبلج",
    "مدبلجه",
    "بجوده",
];
/// The same in two words.
const END_NAME_PAIRS: [(&str, &str); 22] = [
    ("web", "dl"),
    ("web", "rip"),
    ("web", "series"),
    ("tv", "series"),
    ("blu", "ray"),
    ("dual", "audio"),
    ("multi", "audio"),
    ("full", "movie"),
    ("full", "episode"),
    ("full", "episodes"),
    ("all", "episodes"),
    ("all", "seasons"),
    ("complete", "season"),
    ("complete", "series"),
    ("watch", "online"),
    ("online", "free"),
    ("free", "online"),
    ("online", "hd"),
    ("free", "download"),
    ("download", "free"),
    ("eng", "sub"),
    ("eng", "subs"),
];
/// Languages that are named for the sound of a film. A name may end with one of them only in theory.
const SOUND_LANGUAGES: [&str; 11] = [
    "hindi",
    "tamil",
    "telugu",
    "malayalam",
    "kannada",
    "bengali",
    "punjabi",
    "marathi",
    "urdu",
    "gujarati",
    "hinglish",
];
/// Languages a name may well end with; alone they say nothing.
const OTHER_LANGUAGES: [&str; 14] = [
    "english",
    "arabic",
    "spanish",
    "french",
    "german",
    "italian",
    "portuguese",
    "russian",
    "turkish",
    "korean",
    "japanese",
    "chinese",
    "thai",
    "persian",
];
/// What makes a language before it a translation: "English Dubbed", "Arabic Subtitles".
const TRANSLATED: [&str; 8] = [
    "dub",
    "dubbed",
    "sub",
    "subs",
    "subbed",
    "subtitle",
    "subtitles",
    "audio",
];
/// Words behind a name that belong to a version of it, once something else shows where it ends.
const VERSION: [&str; 9] = [
    "uncut",
    "unrated",
    "extended",
    "proper",
    "repack",
    "remastered",
    "org",
    "hq",
    "dub",
];
/// Words that follow a year and never a number of the name.
const BEHIND_YEAR: [&str; 8] = [
    "directors",
    "theatrical",
    "imax",
    "dual",
    "multi",
    "cam",
    "ts",
    "web",
];
/// Words behind a name that are never its last ones ("complete", "online", "all episodes" ...).
const BEHIND_NAME: [&str; 11] = [
    "hd",
    "كامل",
    "كامله",
    "اون",
    "لاين",
    "اونلاين",
    "مباشر",
    "جميع",
    "الحلقات",
    "حلقات",
    "للعربيه",
];
/// What shows that "Watch" in front is no part of the name.
const WATCHED_AT: [&str; 6] = ["online", "free", "episode", "episodes", "movie", "stream"];
/// Words that are no name by themselves.
const NO_NAME: [&str; 5] = ["the", "a", "an", "and", "of"];

/// A word of a provider's name, as written and in one spelling. Without a letter or digit it is a
/// separator: "|", "–".
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Word {
    pub(crate) text: String,
    pub(crate) folded: String,
    /// It stood in brackets.
    pub(crate) is_aside: bool,
}

impl Word {
    pub(crate) fn new(text: &str, is_aside: bool) -> Self {
        Self {
            text: text.to_owned(),
            folded: folded(text),
            is_aside,
        }
    }

    /// The year it is, if it can be one.
    pub(crate) fn year(&self) -> Option<i32> {
        self.folded.parse().ok().filter(|number| is_year(*number))
    }

    fn is_one_of(&self, wanted: &[&str]) -> bool {
        wanted.contains(&self.folded.as_str())
    }

    pub(crate) fn is_separator(&self) -> bool {
        self.folded.is_empty()
    }

    pub(crate) fn is_before_name(&self) -> bool {
        self.is_one_of(&BEFORE_NAME)
    }

    pub(crate) fn is_behind_name(&self) -> bool {
        self.is_one_of(&BEHIND_NAME)
    }

    /// Whether it belongs to a version of the film and not to its name.
    pub(crate) fn is_of_a_version(&self) -> bool {
        self.is_one_of(&VERSION) || self.is_one_of(&SOUND_LANGUAGES)
    }

    /// Whether it may stand right behind the year the title came out.
    pub(crate) fn may_follow_a_year(&self) -> bool {
        self.is_separator()
            || self.is_behind_name()
            || self.is_of_a_version()
            || self.is_language()
            || self.is_one_of(&BEHIND_YEAR)
    }

    pub(crate) fn could_be_a_name(&self) -> bool {
        !self.is_aside && !self.is_separator() && !self.is_one_of(&NO_NAME)
    }

    fn is_language(&self) -> bool {
        let is_one =
            |word: &str| SOUND_LANGUAGES.contains(&word) || OTHER_LANGUAGES.contains(&word);
        // "Hindi-English" is one word here.
        let parts: Vec<String> = self.text.split(['-', '+', '/']).map(folded).collect();
        parts.iter().all(|part| is_one(part))
    }

    /// "1080p", "x264", also in "720p/1080p".
    fn holds_a_quality(&self) -> bool {
        self.text
            .split(|c: char| !c.is_alphanumeric())
            .any(is_quality)
    }
}

/// "480p", "1080i", "2160P".
fn is_quality(word: &str) -> bool {
    let digits = word.trim_end_matches(['p', 'P', 'i']);
    digits.len() + 1 == word.len()
        && (3..=4).contains(&digits.len())
        && digits.bytes().all(|byte| byte.is_ascii_digit())
}

/// Whether the name of the title ends before the first of `words`.
pub(crate) fn ends_name(words: &[Word]) -> bool {
    let Some(first) = words.first() else {
        return false;
    };
    // A page's own parts: "Sample Film | 2010 | Hindi".
    if first.text == "|" || first.is_one_of(&END_NAME) || first.holds_a_quality() {
        return true;
    }
    let mut next = words.iter().skip(1).filter(|word| !word.is_separator());
    let Some(second) = next.next() else {
        return first.text.contains(['-', '+', '/']) && first.is_language();
    };
    let pair = (first.folded.as_str(), second.folded.as_str());
    let is_translation =
        first.is_language() && (second.is_one_of(&TRANSLATED) || second.is_language());
    is_translation
        || END_NAME_PAIRS.contains(&pair)
        || (pair.0 == "in" && second.is_one_of(&SOUND_LANGUAGES))
        || (first.text.contains(['-', '+', '/']) && first.is_language())
}

/// How many of the first of `words` are a page's own ("Watch Online ...").
pub(crate) fn words_before_name(words: &[Word]) -> usize {
    let [first, rest @ ..] = words else {
        return 0;
    };
    if first.is_separator() || first.is_before_name() {
        return 1;
    }
    let pair = rest
        .first()
        .map(|second| (first.folded.as_str(), second.folded.as_str()));
    if matches!(
        pair,
        Some(("watch", "online" | "free") | ("free", "download"))
    ) {
        return 2;
    }
    // "Watch Sample Film Full Movie Online", but not "Watch the Sample".
    let is_page =
        first.folded == "watch" && rest.iter().skip(1).any(|word| word.is_one_of(&WATCHED_AT));
    usize::from(is_page)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(text: &str) -> Vec<Word> {
        text.split_whitespace()
            .map(|word| Word::new(word, false))
            .collect()
    }

    #[test]
    fn ends_name_at_what_pages_add_and_not_at_words_of_a_name() {
        for text in [
            "1080p",
            "WEB-DL",
            "Blu-Ray x",
            "WEB DL",
            "Dual Audio",
            "Hindi Dubbed",
            "Hindi + English",
            "Hindi-English",
            "English Subtitles",
            "in Hindi",
            "Full Movie",
            "720p/1080p",
            "مترجمة",
        ] {
            assert!(ends_name(&words(text)), "{text}");
        }
        for text in [
            "Web",
            "Blue Ray",
            "Dual",
            "Hindi",
            "English",
            "English Sample",
            "in Spanish",
            "Full Moon",
            "2010",
            "100",
            "Spider-Sample",
            "HD",
            "",
        ] {
            assert!(!ends_name(&words(text)), "{text}");
        }
    }

    #[test]
    fn words_before_name_watch_only_counts_with_more_of_the_page() {
        for (text, count) in [
            ("Download Sample", 1),
            ("Watch Online Sample", 2),
            ("Watch Sample Film Online", 1),
            ("Watch Sample Show Episode 5", 1),
            ("Watch the Sample", 0),
            ("Watch", 0),
            ("مشاهدة فيلم Sample", 1),
            ("Sample Watch Online", 0),
            ("", 0),
        ] {
            assert_eq!(words_before_name(&words(text)), count, "{text}");
        }
    }
}
