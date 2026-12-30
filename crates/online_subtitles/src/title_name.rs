//! Takes the name of a title out of what a provider calls it: in Arabic or English, with "watch" and
//! "dubbed" around it, with qualities, the year and the season inside.

use crate::provider_words::{ends_name, words_before_name, Word};
use crate::season_words::{told_place, ToldPlace};
use crate::spelling::with_plain_digits;
use crate::video_query::TitleKind;

/// The first year films were made; a smaller number is no year.
const FIRST_YEAR: i32 = 1890;
/// The last number read as a year.
const LAST_YEAR: i32 = 2035;
/// The most characters of a name that are sent to a site.
const MAX_NAME_CHARS: usize = 80;

/// A provider's name taken apart.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CleanName {
    /// The name itself, in the provider's spelling.
    pub(crate) name: String,
    /// The year, from the provider or else from the name.
    pub(crate) year: Option<i32>,
    /// The season the name tells.
    pub(crate) season: Option<u32>,
    /// The episode the name tells, when the page is one of a single episode.
    pub(crate) episode: Option<u32>,
}

impl CleanName {
    /// "Sample Film 2010" read as a name and a year, for when no title is called so.
    pub(crate) fn with_its_number_as_year(&self) -> Option<Self> {
        let (name, number) = self.name.rsplit_once(' ')?;
        let year = number.parse().ok().filter(|number| is_year(*number))?;
        (self.year.is_none() && !name.trim().is_empty()).then(|| Self {
            name: name.trim().to_owned(),
            year: Some(year),
            ..self.clone()
        })
    }
}

/// Takes the name of a title of this `kind` out of what a provider calls it.
pub(crate) fn clean_name(raw: &str, year: Option<i32>, kind: TitleKind) -> CleanName {
    let all = words_of(&with_plain_digits(raw));
    let bracketed_year = all.iter().filter(|word| word.is_aside).find_map(Word::year);
    let words = without_front(&all);
    let known = year.filter(|year| is_year(*year));
    // A film may be called "Sample Season 2"; only one episode of one season is certainly no film.
    let place = told_place(words).filter(|told| kind == TitleKind::Series || told.is_one_episode());
    // The year of a later season is not the one the title is filed under.
    let bracketed_year =
        bracketed_year.filter(|_| place.is_none_or(|told| !told.is_later_season()));
    let known = known.or(bracketed_year);
    let known_end = KnownEnd {
        year: known,
        place_at: place.map_or(words.len(), |told| told.at),
        has_front: words.len() < all.len(),
    };
    let end = end_of_name(words, &known_end);
    let is_cut = end < words.len();
    let name = words.get(..end).unwrap_or_default();
    let mut name: Vec<&Word> = name.iter().filter(|word| !word.is_aside).collect();
    while name.len() > 1
        && name
            .last()
            .is_some_and(|word| is_leftover(word, is_cut, kind))
    {
        name.pop();
    }
    let name: Vec<&str> = name.into_iter().map(|word| word.text.as_str()).collect();
    let name: String = name.join(" ").chars().take(MAX_NAME_CHARS).collect();
    CleanName {
        name: name.trim_end_matches([' ', ':', ',', ';', '-']).to_owned(),
        year: known.or_else(|| year_behind(words, end, place)),
        season: place.and_then(|told| told.season),
        episode: place.and_then(|told| told.episode),
    }
}

pub(crate) fn is_year(number: i32) -> bool {
    (FIRST_YEAR..=LAST_YEAR).contains(&number)
}

/// The words of `raw`. A release name used as a title ("Sample.Film.2010.1080p") is taken apart at
/// its dots, a name with dots in it ("S.M.P.L") is not.
fn words_of(raw: &str) -> Vec<Word> {
    let is_one_word = !raw.trim().contains(char::is_whitespace);
    if is_one_word && raw.contains(['.', '_']) {
        let words = split_words(&raw.replace(['.', '_'], " "));
        let ends = |at: usize| words.get(at..).is_some_and(ends_name);
        if told_place(&words).is_some() || (1..words.len()).any(ends) {
            return words;
        }
    }
    split_words(raw)
}

/// The words of `text`; those in brackets are marked, and a page's "|" stands alone.
fn split_words(text: &str) -> Vec<Word> {
    let mut words: Vec<Word> = Vec::new();
    let (mut word, mut depth) = (String::new(), 0_u32);
    let mut push = |word: &mut String, is_aside: bool| {
        if !word.is_empty() {
            // "(500) Days of Sample": a number in front that is no year belongs to the name.
            let is_number = word.parse::<i32>().is_ok_and(|number| !is_year(number));
            let is_aside = is_aside && !(words.is_empty() && is_number);
            words.push(Word::new(&std::mem::take(word), is_aside));
        }
    };
    for c in text.chars() {
        match c {
            '(' | '[' | '{' => {
                push(&mut word, depth > 0);
                depth += 1;
            }
            ')' | ']' | '}' if depth > 0 => {
                push(&mut word, true);
                depth -= 1;
            }
            '|' => {
                push(&mut word, depth > 0);
                push(&mut "|".to_owned(), depth > 0);
            }
            _ if c.is_whitespace() => push(&mut word, depth > 0),
            _ => word.push(c),
        }
    }
    push(&mut word, depth > 0);
    if words.iter().all(|word| word.is_aside) {
        // The whole name stands in brackets.
        words.iter_mut().for_each(|word| word.is_aside = false);
    }
    words
}

/// `words` from the first one that can be the name's.
fn without_front(mut words: &[Word]) -> &[Word] {
    loop {
        let is_aside = words.first().is_some_and(|word| word.is_aside);
        let count = if is_aside {
            1
        } else {
            words_before_name(words)
        };
        let rest = words.get(count..).unwrap_or_default();
        let name = rest.iter().position(|word| !word.is_aside);
        let is_name = name
            .and_then(|at| rest.get(at..))
            .is_some_and(|rest| !ends_name(rest));
        if count == 0 || !is_name {
            return words;
        }
        words = rest;
    }
}

/// What is known about where the name ends before looking for it.
struct KnownEnd {
    /// The year the provider gives or puts in brackets.
    year: Option<i32>,
    /// Where the season or episode is told, else behind the last word.
    place_at: usize,
    /// Whether words of the page stood in front.
    has_front: bool,
}

/// How many of `words` stand before the first that cannot be the name's.
fn end_of_name(words: &[Word], known: &KnownEnd) -> usize {
    (1..words.len())
        .filter(|at| {
            let before = words.get(..*at).unwrap_or_default();
            before.iter().any(Word::could_be_a_name)
        })
        .find(|at| {
            *at >= known.place_at
                || words.get(*at..).is_some_and(ends_name)
                || is_the_year(words, *at, known)
        })
        .unwrap_or(words.len())
}

/// Whether the word at `at` is the year the title came out and not a number of its name: it stands
/// in brackets, is the known one, or something that is no name follows.
fn is_the_year(words: &[Word], at: usize, known: &KnownEnd) -> bool {
    let Some((word, year)) = words.get(at).and_then(|word| Some((word, word.year()?))) else {
        return false;
    };
    if word.is_aside {
        return true;
    }
    if let Some(known) = known.year {
        return year.abs_diff(known) <= 1;
    }
    let rest = words.get(at + 1..).unwrap_or_default();
    match rest.first() {
        None => known.has_front,
        Some(next) => {
            at + 1 == known.place_at || next.is_aside || next.may_follow_a_year() || ends_name(rest)
        }
    }
}

/// The year among the words behind the name, which end at `end`.
fn year_behind(words: &[Word], end: usize, place: Option<ToldPlace>) -> Option<i32> {
    // "Season 2 (2019)" is the year of that season.
    let until = place
        .filter(ToldPlace::is_later_season)
        .map_or(words.len(), |told| told.at);
    words.get(end..until)?.iter().find_map(Word::year)
}

/// Whether the last word of a name is none of it. Some words only count when more of the page
/// followed (`is_cut`): a name may end with them.
fn is_leftover(word: &Word, is_cut: bool, kind: TitleKind) -> bool {
    word.is_separator()
        || word.is_behind_name()
        || (is_cut && word.is_of_a_version())
        || (is_cut && kind == TitleKind::Series && word.folded == "complete")
}

#[cfg(test)]
#[path = "title_name_tests.rs"]
mod tests;
