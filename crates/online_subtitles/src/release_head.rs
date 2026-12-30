//! Takes a release name apart: the words of its title, and what stands behind them.

use std::collections::HashSet;

use crate::release_name::{episodes_at, is_about_the_picture, ReleaseName};
use crate::spelling::folded_words;

/// The fewest letters of a name that can speak against a file.
pub(crate) const MIN_LETTERS: usize = 4;
/// Words behind a title that may tell the season and the episode, and one more.
const MAX_PLACE_WORDS: usize = 5;
const ARTICLES: [&str; 3] = ["the", "a", "an"];
/// Words before the number of a part.
const PART_WORDS: [&str; 5] = ["part", "pt", "chapter", "vol", "volume"];
const ROMANS: [(&str, u32); 7] = [
    ("ii", 2),
    ("iii", 3),
    ("iv", 4),
    ("vi", 6),
    ("vii", 7),
    ("viii", 8),
    ("ix", 9),
];

/// The part of a release name that holds the title.
pub(crate) struct Head {
    /// All words of the name.
    pub(crate) words: Vec<String>,
    /// How many of them stand before the first number, year, episode or word about the picture.
    pub(crate) title: usize,
    /// Whether something behind the title makes it a release name.
    is_release: bool,
}

impl Head {
    pub(crate) fn of(release: &ReleaseName) -> Self {
        let words = title_words(without_group(release.text()));
        let is_number = |word: &str| word.bytes().all(|byte| byte.is_ascii_digit());
        let is_marker = |at: usize, word: &String| {
            let is_place = matches!(word.as_str(), "season" | "episode" | "ep");
            is_place
                || is_told_place(word)
                || is_about_the_picture(word)
                || (at > 0 && is_number(word))
        };
        let title = words
            .iter()
            .enumerate()
            .position(|(at, word)| is_marker(at, word));
        let title = title.unwrap_or(words.len());
        let is_release = words.iter().skip(title).any(|word| {
            is_told_place(word) || is_about_the_picture(word) || year_in(word).is_some()
        });
        Self {
            words,
            title,
            is_release,
        }
    }

    pub(crate) fn title_words(&self) -> &[String] {
        self.words.get(..self.title).unwrap_or_default()
    }

    /// Whether there is a title to read: enough letters, in a script names are compared in.
    pub(crate) fn names_a_title(&self) -> bool {
        let title = joined(self.title_words());
        self.is_release
            && title.is_ascii()
            && title.bytes().filter(u8::is_ascii_alphabetic).count() >= MIN_LETTERS
    }

    /// The words that are `name`, which begins in the title and may go on in a number.
    pub(crate) fn run_of(&self, name: &str) -> Option<std::ops::Range<usize>> {
        (0..self.title).find_map(|start| {
            let mut left = name;
            for (at, word) in self.words.iter().enumerate().skip(start) {
                left = left.strip_prefix(word.as_str())?;
                if left.is_empty() {
                    return Some(start..at + 1);
                }
            }
            None
        })
    }

    /// The season and episode told right behind the title in another form than "S01E02"; the
    /// title's own `numbers` ("Sample Psycho 100") are skipped.
    pub(crate) fn bare_place(&self, numbers: &HashSet<u32>) -> (Option<u32>, Option<u32>) {
        let is_of_the_title =
            |word: &&String| word.parse().is_ok_and(|number| numbers.contains(&number));
        let behind = self.words.iter().skip(self.title);
        let behind: Vec<&str> = behind
            .skip_while(is_of_the_title)
            .map(String::as_str)
            .take(MAX_PLACE_WORDS)
            .collect();
        bare_place(&behind)
    }

    pub(crate) fn years(&self) -> Vec<i32> {
        let next = self.words.iter().skip(1).map(Some).chain([None]);
        let words = self.words.iter().zip(next).skip(1);
        // "1920 x 1080" is a size.
        words
            .filter(|(_, next)| next.is_none_or(|next| next != "x"))
            .filter_map(|(word, _)| year_in(word))
            .collect()
    }

    /// "Sample.Show.2018.S01E01": which one of that name it is.
    pub(crate) fn year_before_the_episode(&self) -> Option<i32> {
        let mut behind = self.words.iter().skip(self.title.max(1));
        let year = behind.next().and_then(|word| year_in(word))?;
        behind
            .next()
            .is_some_and(|word| is_told_place(word))
            .then_some(year)
    }
}

/// "S01E02", "7x11", "S01", "E02".
fn is_told_place(word: &str) -> bool {
    let number = word
        .strip_prefix("ep")
        .or_else(|| word.strip_prefix(['s', 'e']));
    let is_short = number.is_some_and(|number| {
        (1..=4).contains(&number.len()) && number.bytes().all(|byte| byte.is_ascii_digit())
    });
    is_short || episodes_at(word).is_some()
}

/// The season and episode at the start of what follows a title, where they are not written as
/// "S01E02": "S4 01", "Season 2 Ep 01", "Episode 12", "646". Two numbers in a row say nothing: they
/// may be a range, or the sound.
fn bare_place(words: &[&str]) -> (Option<u32>, Option<u32>) {
    let number = |word: &str| -> Option<u32> {
        let is_short = word.len() <= 4 && word.bytes().all(|byte| byte.is_ascii_digit());
        is_short.then(|| word.parse().ok())?
    };
    let (season, rest) = match words {
        ["season", told, rest @ ..] if number(told).is_some() => (number(told), rest),
        [first, rest @ ..] => match first.strip_prefix('s').and_then(number) {
            Some(season) => (Some(season), rest),
            None => (None, words),
        },
        [] => (None, words),
    };
    let episode = match rest {
        ["episode" | "ep", told, ..] => number(told),
        [told, next, ..] if number(told).is_some() && number(next).is_some() => None,
        [told, ..] if told.len() > 1 && year_in(told).is_none() => {
            let bare = told.strip_prefix("ep").or_else(|| told.strip_prefix('e'));
            number(bare.unwrap_or(told))
        }
        _ => None,
    };
    (season, episode)
}

fn year_in(word: &str) -> Option<i32> {
    let is_year = word.len() == 4 && (word.starts_with("19") || word.starts_with("20"));
    is_year.then(|| word.parse().ok())?
}

/// The first line of a release name without the group in brackets in front of it.
fn without_group(text: &str) -> &str {
    let mut rest = text.lines().next().unwrap_or_default();
    loop {
        rest = rest
            .trim_start_matches(|c: char| !c.is_alphanumeric() && !matches!(c, '[' | '(' | '{'));
        let close = match rest.chars().next() {
            Some('[') => ']',
            Some('(') => ')',
            Some('{') => '}',
            _ => return rest,
        };
        let Some((_, behind)) = rest.split_once(close) else {
            return rest;
        };
        if !behind.chars().any(char::is_alphanumeric) {
            return rest;
        }
        rest = behind;
    }
}

/// The words as one, without an article in front of others.
pub(crate) fn joined(words: &[String]) -> String {
    let words = match words {
        [article, rest @ ..] if !rest.is_empty() && ARTICLES.contains(&article.as_str()) => rest,
        _ => words,
    };
    words.concat()
}

/// The words of a name with its number in one form: "Part Two", "Pt. II" and "2" are the same.
pub(crate) fn title_words(text: &str) -> Vec<String> {
    let mut words = folded_words(text).into_iter().peekable();
    let mut told = Vec::new();
    while let Some(word) = words.next() {
        let is_part = PART_WORDS.contains(&word.as_str());
        let number = if is_part {
            words.next_if(|next| part_number(next).is_some())
        } else {
            None
        };
        let number = match number {
            Some(next) => part_number(&next),
            None => roman_number(&word),
        };
        told.push(number.map_or(word, |number| number.to_string()));
    }
    told
}

/// "ii" to "ix"; "i" and "v" mean other things as well.
fn roman_number(word: &str) -> Option<u32> {
    ROMANS
        .iter()
        .find(|(roman, _)| *roman == word)
        .map(|(_, number)| *number)
}

/// The number behind "part": "2", "ii", "two".
fn part_number(word: &str) -> Option<u32> {
    let written = ["one", "two", "three", "four", "five"];
    let written = written.iter().position(|one| *one == word);
    let written = written.and_then(|at| u32::try_from(at + 1).ok());
    let single = match word {
        "i" => Some(1),
        "v" => Some(5),
        _ => None,
    };
    written
        .or(single)
        .or_else(|| roman_number(word))
        .or_else(|| word.parse().ok())
}
