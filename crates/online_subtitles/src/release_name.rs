//! Reads what a release name tells: where the picture came from, who released it, which episodes it
//! holds, and what makes a subtitle unfit. Names are written by hand, so what is not clear says
//! nothing instead of something wrong.

use std::ops::RangeInclusive;

/// Where a release's picture came from. Files made for the same kind mostly start at the same moment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PictureSource {
    /// A streaming service.
    Web,
    /// A Blu-ray disc.
    BluRay,
    /// A television recording.
    Television,
    /// A DVD.
    Dvd,
}

const WEB: [&str; 12] = [
    "web",
    "webrip",
    "webdl",
    "amzn",
    "nf",
    "dsnp",
    "hmax",
    "atvp",
    "hulu",
    "pcok",
    "crunchyroll",
    "netflix",
];
const BLU_RAY: [&str; 9] = [
    "bluray", "blu", "brrip", "bdrip", "bdremux", "bd", "bdrmux", "uhd", "brip",
];
const TELEVISION: [&str; 6] = ["hdtv", "hdtvrip", "tvrip", "pdtv", "dsr", "dvb"];
const DVD: [&str; 6] = ["dvd", "dvdrip", "dvdscr", "dvdscreener", "dvd5", "dvd9"];
/// Filmed off a cinema's screen, or its sound taken there.
const CINEMA: [&str; 14] = [
    "cam",
    "camrip",
    "hdcam",
    "hqcam",
    "ts",
    "hdts",
    "tsrip",
    "telesync",
    "tc",
    "hdtc",
    "telecine",
    "predvd",
    "predvdrip",
    "pdvd",
];
const TRAILER: [&str; 3] = ["trailer", "teaser", "sample"];
const MACHINE: [&str; 11] = [
    "ai",
    "chatgpt",
    "gpt",
    "whisper",
    "autotranslated",
    "machine",
    "machinetranslated",
    "deepl",
    "googletranslate",
    "gemini",
    "mtl",
];
/// Words that say how a picture is stored; a release has at least one, and none names a group.
const TECHNICAL: [&str; 30] = [
    "2160p", "1440p", "1080p", "1080i", "720p", "576p", "540p", "480p", "360p", "4k", "x264",
    "x265", "h264", "h265", "264", "265", "hevc", "avc", "av1", "xvid", "divx", "aac", "ac3",
    "dts", "ddp5", "hdr", "hdr10", "10bit", "8bit", "atmos",
];
const FILE_ENDINGS: [&str; 8] = [
    ".mkv", ".mp4", ".avi", ".m3u8", ".ts", ".srt", ".ass", ".webm",
];
/// The shortest word taken for a release group.
const MIN_GROUP_CHARS: usize = 3;
/// The most episodes in one file ("E11-E12"); a bigger step is another number.
const MAX_EPISODES_IN_FILE: u32 = 4;

/// A release name in small words.
#[derive(Debug, Clone, Default)]
pub(crate) struct ReleaseName {
    lowered: String,
    words: Vec<String>,
}

impl ReleaseName {
    pub(crate) fn new(text: &str) -> Self {
        let lowered = text.trim().to_lowercase();
        let ending = FILE_ENDINGS
            .iter()
            .find(|ending| lowered.ends_with(**ending));
        let lowered = match ending.and_then(|ending| lowered.strip_suffix(ending)) {
            Some(stem) => stem.to_owned(),
            None => lowered,
        };
        let words = words_of(&lowered);
        Self { lowered, words }
    }

    /// The name in lower case, without the file's ending.
    pub(crate) fn text(&self) -> &str {
        &self.lowered
    }

    /// What follows the title: the words after the year or the episode, else after a number, else
    /// all but the first. A film may be called "Cam" or "The Trailer" and a series "Ai no Sample"; a
    /// release says those words before the year or the number.
    fn details(&self) -> &[String] {
        let is_year =
            |word: &String| word.len() == 4 && (word.starts_with("19") || word.starts_with("20"));
        let is_episode = |word: &String| episodes_at(word).is_some();
        let is_number = |word: &String| word.bytes().all(|byte| byte.is_ascii_digit());
        let place = |fits: &dyn Fn(&String) -> bool| self.words.iter().position(fits);
        let from = place(&|word| is_year(word) || is_episode(word))
            .or_else(|| place(&is_number))
            .unwrap_or(0);
        self.words.get(from + 1..).unwrap_or_default()
    }

    fn says_one_of(&self, wanted: &[&str]) -> bool {
        self.details()
            .iter()
            .any(|word| wanted.contains(&word.as_str()))
    }

    pub(crate) fn source(&self) -> Option<PictureSource> {
        [
            (&WEB[..], PictureSource::Web),
            (&BLU_RAY[..], PictureSource::BluRay),
            (&TELEVISION[..], PictureSource::Television),
            (&DVD[..], PictureSource::Dvd),
        ]
        .into_iter()
        .find(|(words, _)| self.says_one_of(words))
        .map(|(_, source)| source)
    }

    pub(crate) fn is_cinema_recording(&self) -> bool {
        self.says_one_of(&CINEMA)
    }

    pub(crate) fn is_trailer(&self) -> bool {
        self.says_one_of(&TRAILER)
    }

    pub(crate) fn is_machine_made(&self) -> bool {
        self.says_one_of(&MACHINE)
    }

    /// One of the two halves a film was once split into ("CD1").
    pub(crate) fn is_half_a_film(&self) -> bool {
        let details = self.details();
        let is_disc_number = |word: &String| matches!(word.as_str(), "1" | "2" | "3");
        details
            .iter()
            .any(|word| matches!(word.as_str(), "cd1" | "cd2" | "cd3"))
            || details
                .windows(2)
                .any(|pair| matches!(pair, [cd, number] if cd == "cd" && is_disc_number(number)))
    }

    /// Timed for 25 pictures a second, as European television and DVDs are.
    pub(crate) fn is_for_25_fps(&self) -> bool {
        self.says_one_of(&["25fps", "pal"])
    }

    /// Who released the video of this name; `None` when the name does not read like a release.
    pub(crate) fn group(&self) -> Option<&str> {
        let is_technical = |word: &String| TECHNICAL.contains(&word.as_str());
        if !self.words.iter().any(is_technical) && self.source().is_none() {
            return None;
        }
        // "…x264-GROUP[site]" names it after the last dash, "….x264.GROUP" at the end.
        let after_dash = self
            .lowered
            .rsplit_once('-')
            .and_then(|(_, rest)| words_of(rest).into_iter().next());
        let candidate = after_dash.or_else(|| self.words.last().cloned())?;
        let word = self.words.iter().rev().find(|word| **word == candidate)?;
        let is_name = word.chars().count() >= MIN_GROUP_CHARS
            && word.chars().any(char::is_alphabetic)
            && !is_technical(word)
            && !WEB.contains(&word.as_str())
            && !BLU_RAY.contains(&word.as_str())
            && episodes_at(word).is_none();
        is_name.then_some(word.as_str())
    }

    /// How much the name says of the release: the group more than the kind of source.
    pub(crate) fn tells(&self) -> u8 {
        2 * u8::from(self.group().is_some()) + u8::from(self.source().is_some())
    }

    /// Whether this name mentions the release group `group`.
    pub(crate) fn mentions(&self, group: &str) -> bool {
        self.words.iter().any(|word| word == group)
    }

    /// The season and the episodes the name tells: "S07E11E12", "s7 e11-12", "7x11".
    pub(crate) fn episodes(&self) -> Option<(u32, RangeInclusive<u32>)> {
        let mut starts = self
            .lowered
            .char_indices()
            .scan(' ', |before, (at, c)| {
                Some((std::mem::replace(before, c), at))
            })
            .filter(|(before, _)| !before.is_alphanumeric());
        starts.find_map(|(_, at)| self.lowered.get(at..).and_then(episodes_at))
    }
}

/// Whether `word` tells how or where a picture was made, which no title does by itself.
pub(crate) fn is_about_the_picture(word: &str) -> bool {
    let is_source = |words: &[&str]| words.contains(&word);
    TECHNICAL.contains(&word)
        || is_source(&BLU_RAY)
        || is_source(&TELEVISION)
        || is_source(&DVD)
        || matches!(
            word,
            "webrip" | "webdl" | "hdrip" | "hdcam" | "hdts" | "camrip" | "amzn"
        )
        || word == "web"
}

fn words_of(text: &str) -> Vec<String> {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_owned)
        .collect()
}

/// The season and episodes named at the very start of `text`.
pub(crate) fn episodes_at(text: &str) -> Option<(u32, RangeInclusive<u32>)> {
    // "S01E02", "Se01.Ep002".
    let after_s = text
        .strip_prefix("se")
        .filter(|rest| rest.starts_with(|c: char| c.is_ascii_digit()))
        .or_else(|| text.strip_prefix('s'));
    let (season, rest) = match after_s {
        Some(rest) => {
            let (season, rest) = number(rest, 2)?;
            (season, after_letter_e(skip_spaces(rest))?)
        }
        None => {
            let (season, rest) = number(text, 2)?;
            let rest = rest.strip_prefix('x')?;
            // "7x11", but not "1920x1080" (four digits before) or "2x4" (one after).
            number(rest, 3).filter(|(_, after)| rest.len() - after.len() >= 2)?;
            (season, rest)
        }
    };
    let (first, mut rest) = number(rest, 4)?;
    let mut last = first;
    while let Some((next, after)) = next_episode(rest) {
        let is_next = next > last && next - first < MAX_EPISODES_IN_FILE;
        if !is_next {
            break;
        }
        (last, rest) = (next, after);
    }
    Some((season, first..=last))
}

/// Another episode of the same file: "E12", "-E12", " & e12", or a bare "-12".
fn next_episode(text: &str) -> Option<(u32, &str)> {
    let spaced = text.trim_start_matches([' ', '.', '_', '-', '&', '+']);
    if let Some(found) = after_letter_e(spaced).and_then(|rest| number(rest, 4)) {
        return Some(found);
    }
    number(text.strip_prefix('-')?, 4)
}

fn skip_spaces(text: &str) -> &str {
    text.trim_start_matches([' ', '.', '_', '-'])
}

fn after_letter_e(text: &str) -> Option<&str> {
    text.strip_prefix("ep").or_else(|| text.strip_prefix('e'))
}

/// A number of at most `most` digits at the start of `text`, and what follows it. No number when
/// more digits follow, or a letter that makes it a size ("720p").
fn number(text: &str, most: usize) -> Option<(u32, &str)> {
    let digits = text.bytes().take_while(u8::is_ascii_digit).count();
    if digits == 0 || digits > most {
        return None;
    }
    let (number, rest) = text.split_at_checked(digits)?;
    (!rest.starts_with(['p', 'i'])).then(|| number.parse().ok().map(|n| (n, rest)))?
}

#[cfg(test)]
#[path = "release_name_tests.rs"]
mod tests;
