//! Whether the name of a release says that it belongs to another title. Sites file some subtitles
//! under the wrong one, and their length alone does not always show it.
//!
//! Only what is clear counts: a name in another script, an abbreviation, a small slip, a name
//! without any title in it, or one that several uploaders use say nothing against a file.

use std::collections::{HashMap, HashSet};

use crate::release_head::{joined, title_words, Head, MIN_LETTERS};
use crate::release_name::ReleaseName;
use crate::spelling::folded;
use crate::subtitle_site::SiteTitle;
use crate::video_query::Place;

/// So many files with one name the site does not list make it another name of the title.
const MIN_AGREEING: usize = 3;
/// The fewest episodes in a season of the shows whose episodes are counted through.
const MIN_SEASON_EPISODES: u32 = 10;
/// Letters of a name for each one that may be wrong.
const LETTERS_PER_SLIP: usize = 6;
/// The longest name compared letter by letter.
const MAX_COMPARED: usize = 60;
/// Words in a release that say nothing about which title it is.
const NEUTRAL: [&str; 14] = [
    "the", "a", "an", "and", "tv", "us", "uk", "series", "season", "complete", "part", "episode",
    "ep", "i",
];
const FILM_WORDS: [&str; 4] = ["movie", "film", "gekijouban", "gekijoban"];

/// What the name of a release says about its title.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum TitleSays {
    /// It is the wanted one, or nothing.
    Fits,
    /// The wanted one and more: another season's name, a special.
    MoreThanTheName,
    /// Another title or another episode, or a film where an episode is wanted.
    Another,
}

/// The names a title goes by.
#[derive(Debug, Clone, Default)]
pub(crate) struct TitleNames {
    names: Vec<Name>,
    /// Numbers in its names; "2" when it is a second part.
    numbers: HashSet<u32>,
    year: Option<i32>,
    /// Its own name is in another script, so uploaders write it the way they hear it.
    is_written_by_ear: bool,
}

#[derive(Debug, Clone)]
struct Name {
    /// Its letters and digits, without the article in front.
    joined: String,
    /// "sot" for "Sample on Trees"; empty for a single word.
    initials: String,
}

impl TitleNames {
    /// The names the site knows and the one the provider uses. Without `title` too little is known
    /// to say what is another one.
    pub(crate) fn new(title: Option<&SiteTitle>, provider_name: &str) -> Self {
        let Some(title) = title else {
            return Self::default();
        };
        let all = [title.name.as_str(), provider_name];
        let all = all
            .into_iter()
            .chain(title.other_names.iter().map(String::as_str));
        let mut names = Self {
            year: title.year,
            is_written_by_ear: title.other_names.first().is_some_and(|own| !is_latin(own)),
            ..Self::default()
        };
        for name in all {
            names.numbers.extend(
                title_words(name)
                    .iter()
                    .filter_map(|word| word.parse::<u32>().ok()),
            );
            names.add(name);
            // "Demon Sample: Sample no Yaiba" goes by either half.
            for part in name
                .split([':', '(', ')', '/', '–'])
                .flat_map(|part| part.split(" - "))
            {
                names.add(part);
            }
        }
        names
    }

    fn add(&mut self, name: &str) {
        let words = title_words(name);
        let joined = joined(&words);
        let is_new = !self.names.iter().any(|known| known.joined == joined);
        if !is_new || !joined.is_ascii() || joined.len() < 2 {
            return;
        }
        let initials = if words.len() > 1 {
            words
                .iter()
                .filter_map(|word| word.chars().next())
                .collect()
        } else {
            String::new()
        };
        self.names.push(Name { joined, initials });
    }

    /// Learns names from the files themselves: one that several of them agree on is a name of the
    /// title the site does not list, and so is what the playing video is called.
    pub(crate) fn learn_from(&mut self, files: &[&ReleaseName], playing: &ReleaseName) {
        if self.names.is_empty() {
            return;
        }
        let playing = Head::of(playing);
        if self.uncovered(&playing).is_some() {
            self.add(&playing.title_words().join(" "));
        }
        let mut unknown: HashMap<String, usize> = HashMap::new();
        let mut readable = 0;
        for head in files
            .iter()
            .map(|file| Head::of(file))
            .filter(Head::names_a_title)
        {
            readable += 1;
            if self.uncovered(&head).is_none() {
                *unknown.entry(head.title_words().join(" ")).or_default() += 1;
            }
        }
        for (name, files) in unknown {
            if files >= MIN_AGREEING && files * 3 >= readable {
                tracing::debug!(files, "a name of the title that the site does not list");
                self.add(&name);
            }
        }
    }

    /// What the name of `release` says about its title when `place` is wanted.
    pub(crate) fn says(&self, release: &ReleaseName, place: Place) -> TitleSays {
        let head = Head::of(release);
        if self.is_of_another_kind(release, &head, place) || self.is_of_another_year(&head, place) {
            return TitleSays::Another;
        }
        let of_episode = match release.episodes() {
            // Those are compared when the files are chosen.
            Some(_) => TitleSays::Fits,
            None => self.says_of_episode(&head, place),
        };
        of_episode.max(self.says_of_title(&head, place))
    }

    fn says_of_title(&self, head: &Head, place: Place) -> TitleSays {
        if self.names.is_empty() {
            return TitleSays::Fits;
        }
        match self.uncovered(head) {
            Some(_) if place == Place::Film && self.is_another_part(head) => TitleSays::Another,
            Some(0) => TitleSays::Fits,
            Some(_) => TitleSays::MoreThanTheName,
            None if !head.names_a_title() || self.is_short_for_it(head) => TitleSays::Fits,
            // "Sample no Na wa 2016" for a title only listed in English.
            None if place == Place::Film && self.is_written_by_ear && self.has_its_year(head) => {
                TitleSays::Fits
            }
            None => TitleSays::Another,
        }
    }

    /// An episode where a film is wanted, or the other way round.
    fn is_of_another_kind(&self, release: &ReleaseName, head: &Head, place: Place) -> bool {
        match place {
            Place::Film => release.episodes().is_some(),
            // Films are filed among the specials.
            Place::Episode {
                season: Some(0), ..
            } => false,
            Place::Episode { .. } => {
                let says = |wanted: &[&str]| {
                    head.words
                        .iter()
                        .any(|word| wanted.contains(&word.as_str()))
                };
                let is_named_so = FILM_WORDS
                    .iter()
                    .any(|film| self.names.iter().any(|name| name.joined.contains(film)));
                release.episodes().is_none()
                    && says(&FILM_WORDS)
                    && !says(&["ep", "episode"])
                    && !is_named_so
            }
        }
    }

    /// A film of the same name from another year, or a series that was made anew.
    fn is_of_another_year(&self, head: &Head, place: Place) -> bool {
        let Some(year) = self.year else {
            return false;
        };
        let is_name =
            |told: i32| u32::try_from(told).is_ok_and(|told| self.numbers.contains(&told));
        let latest = match place {
            Place::Film => year + 1,
            // Seasons are up to two years apart, and some releases tell the year of theirs.
            Place::Episode {
                season: Some(season),
                ..
            } => {
                let seasons = i32::try_from(season).unwrap_or(0).clamp(0, 100);
                year + 2 * seasons + 1
            }
            Place::Episode { season: None, .. } => return false,
        };
        let years = match place {
            Place::Film => head.years(),
            Place::Episode { .. } => head.year_before_the_episode().into_iter().collect(),
        };
        !years.is_empty()
            && !years
                .iter()
                .any(|told| (year - 1..=latest).contains(told) || is_name(*told))
    }

    /// "Sample Show 646", "Sample Show S4 - 01": a number without an "E".
    fn says_of_episode(&self, head: &Head, place: Place) -> TitleSays {
        let Place::Episode {
            season: Some(season @ 1..),
            episode,
        } = place
        else {
            return TitleSays::Fits;
        };
        match head.bare_place(&self.numbers) {
            (Some(named), _) if named != season => TitleSays::Another,
            (_, None) => TitleSays::Fits,
            (_, Some(named)) if named == episode => TitleSays::Fits,
            // A number alone may count through all seasons, but then it is a high one.
            (None, Some(named)) if season > 1 && named >= counted_through(season, episode) => {
                TitleSays::MoreThanTheName
            }
            _ => TitleSays::Another,
        }
    }

    fn has_its_year(&self, head: &Head) -> bool {
        let is_near = |told: &i32| self.year.is_some_and(|year| year.abs_diff(*told) <= 1);
        head.years().iter().any(is_near)
    }

    /// "Sample Film 2" or "Sample Film Part III" for the first one.
    fn is_another_part(&self, head: &Head) -> bool {
        let runs = self
            .names
            .iter()
            .filter_map(|name| head.run_of(&name.joined));
        let Some(end) = runs.map(|run| run.end).max() else {
            return false;
        };
        let mut next = head.words.iter().skip(end);
        let Some(number) = next.next().and_then(|word| word.parse::<u32>().ok()) else {
            return false;
        };
        // "5.1" is the sound, "2 of 2" and "2 CDs" are halves of a film.
        let is_other_count = next.next().is_some_and(|word| {
            matches!(word.as_str(), "of" | "cd" | "cds")
                || word.bytes().all(|b| b.is_ascii_digit()) && word.len() < 3
        });
        !is_other_count && (2..=20).contains(&number) && !self.numbers.contains(&number)
    }

    /// How many words of the title in `head` belong to no name of the wanted one; `None` when none
    /// of its names is there.
    fn uncovered(&self, head: &Head) -> Option<usize> {
        let words = head.title_words();
        let whole = joined(words);
        if whole.is_empty() {
            return None;
        }
        let mut is_covered = vec![false; words.len()];
        let mut is_named = false;
        for name in &self.names {
            if let Some(run) = head.run_of(&name.joined) {
                is_named = true;
                is_covered
                    .iter_mut()
                    .take(run.end)
                    .skip(run.start)
                    .for_each(|one| *one = true);
            }
        }
        if is_named {
            let is_left = |(word, covered): &(&String, &bool)| {
                !**covered && !NEUTRAL.contains(&word.as_str())
            };
            return Some(words.iter().zip(&is_covered).filter(is_left).count());
        }
        let is_part_or_slip = |name: &Name| {
            (whole.len() >= MIN_LETTERS && name.joined.contains(&whole))
                || is_a_slip(&whole, &name.joined)
        };
        self.names.iter().any(is_part_or_slip).then_some(0)
    }

    /// "AoT", "BrBa": the first letters of the words, or some letters of the name in order.
    fn is_short_for_it(&self, head: &Head) -> bool {
        let words = head.title_words();
        let has_initials =
            |name: &Name| !name.initials.is_empty() && words.contains(&name.initials);
        let is_shortened = |name: &Name| match words {
            [word] => {
                word.len() <= 5
                    && word.chars().next() == name.joined.chars().next()
                    && is_within(word, &name.joined)
            }
            _ => false,
        };
        self.names
            .iter()
            .any(|name| has_initials(name) || is_shortened(name))
    }
}

fn is_latin(text: &str) -> bool {
    let folded = folded(text);
    folded.is_ascii()
}

/// The lowest number the episode can have when all seasons before it are counted too.
fn counted_through(season: u32, episode: u32) -> u32 {
    season
        .saturating_sub(1)
        .saturating_mul(MIN_SEASON_EPISODES)
        .saturating_add(episode)
}

/// Whether the letters of `short` stand in `long` in the same order.
fn is_within(short: &str, long: &str) -> bool {
    let mut letters = long.chars();
    short
        .chars()
        .all(|wanted| letters.any(|letter| letter == wanted))
}

/// Whether `one` and `other` differ by no more letters than a slip or another spelling explains.
fn is_a_slip(one: &str, other: &str) -> bool {
    let allowed = one.len().min(other.len()) / LETTERS_PER_SLIP;
    let is_comparable =
        one.len().max(other.len()) <= MAX_COMPARED && one.len().abs_diff(other.len()) <= allowed;
    is_comparable && allowed > 0 && letters_apart(one, other) <= allowed
}

/// How many letters have to be put in, taken out or changed to make `other` of `one`.
fn letters_apart(one: &str, other: &str) -> usize {
    let mut row: Vec<usize> = (0..=other.len()).collect();
    for (at, letter) in one.bytes().enumerate() {
        let mut left = at + 1;
        let mut diagonal = at;
        for (cell, wanted) in row.iter_mut().skip(1).zip(other.bytes()) {
            let changed = diagonal + usize::from(letter != wanted);
            diagonal = *cell;
            *cell = changed.min(left + 1).min(diagonal + 1);
            left = *cell;
        }
        if let Some(first) = row.first_mut() {
            *first = at + 1;
        }
    }
    row.last().copied().unwrap_or(0)
}

#[cfg(test)]
#[path = "release_title_tests.rs"]
mod tests;
