//! Reads which season and episode a provider's name tells: "S02E05", "Season 2 Episode 5",
//! "2nd Season", "الموسم الثاني الحلقة 5".

use crate::provider_words::Word;
use crate::release_name::episodes_at;
use crate::spelling::folded;

const ORDINALS: [&str; 10] = [
    "الاول",
    "الثاني",
    "الثالث",
    "الرابع",
    "الخامس",
    "السادس",
    "السابع",
    "الثامن",
    "التاسع",
    "العاشر",
];

/// Where a name tells a season or episode, and which.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ToldPlace {
    /// The first word that belongs to it.
    pub(crate) at: usize,
    /// The season; `None` when only an episode is told, or several seasons ("Season 1-3").
    pub(crate) season: Option<u32>,
    pub(crate) episode: Option<u32>,
}

impl ToldPlace {
    /// Whether it is one episode of one season, which no film is.
    pub(crate) fn is_one_episode(&self) -> bool {
        self.season.is_some() && self.episode.is_some()
    }

    /// Whether a year behind it is not the one the title came out in.
    pub(crate) fn is_later_season(&self) -> bool {
        match self.season {
            Some(season) => season > 1,
            None => self.episode.is_none(),
        }
    }
}

/// The first season or episode told behind the first of `words`.
pub(crate) fn told_place(words: &[Word]) -> Option<ToldPlace> {
    (1..words.len()).find_map(|at| place_at(words, at))
}

fn place_at(words: &[Word], at: usize) -> Option<ToldPlace> {
    let word = words.get(at)?;
    let rest = words.get(at + 1..).unwrap_or_default();
    let told = |season, episode| {
        Some(ToldPlace {
            at,
            season,
            episode,
        })
    };
    if let Some((season, episodes)) = episodes_at(&word.text.to_lowercase()) {
        let only = episodes.start() == episodes.end();
        return told(Some(season), only.then_some(*episodes.start()));
    }
    if let Some(season) = short_season(&word.text) {
        let is_range = is_followed_by_another(&word.text, rest);
        return told((!is_range).then_some(season), episode_in(rest));
    }
    match word.folded.as_str() {
        "season" | "seasons" | "الموسم" => {
            if let Some(season) = rest.first().and_then(|word| season_number(&word.text)) {
                let is_range = rest
                    .split_first()
                    .is_some_and(|(number, after)| is_followed_by_another(&number.text, after));
                return told((!is_range).then_some(season), episode_in(rest));
            }
            // "2nd Season": the number belongs to it, and a name stands before that.
            let before = at.checked_sub(1).filter(|before| *before > 0)?;
            let season = words
                .get(before)
                .and_then(|word| ordinal_number(&word.folded))?;
            Some(ToldPlace {
                at: before,
                season: Some(season),
                episode: episode_in(rest),
            })
        }
        _ => told(None, Some(episode_number(word, rest.first()?)?)),
    }
}

/// "S02", "s2".
fn short_season(text: &str) -> Option<u32> {
    let digits = text.strip_prefix(['s', 'S'])?;
    let end = digits
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(digits.len());
    let (number, after) = digits.split_at_checked(end)?;
    let is_whole = !after.starts_with(char::is_alphanumeric);
    is_whole.then(|| small_number(number))?
}

/// The number at the start of `text`: "2", "02", "2:", "1-3", or an ordinal in Arabic.
fn season_number(text: &str) -> Option<u32> {
    let folded = folded(text);
    if let Some(at) = ORDINALS.iter().position(|one| *one == folded) {
        return u32::try_from(at + 1).ok();
    }
    let end = text
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(text.len());
    small_number(text.get(..end)?)
}

fn small_number(digits: &str) -> Option<u32> {
    let number = digits.parse().ok()?;
    (1..100).contains(&number).then_some(number)
}

/// Whether `number` is the first of several: "1-3", "1 – 3", "1 to 3", "S01-S03".
fn is_followed_by_another(number: &str, rest: &[Word]) -> bool {
    let is_number = |text: &str| {
        let digits = text.trim_start_matches(['s', 'S']);
        digits.starts_with(|c: char| c.is_ascii_digit())
    };
    if number
        .split_once(['-', '–', '&', '+', ','])
        .is_some_and(|(_, next)| is_number(next))
    {
        return true;
    }
    matches!(rest, [between, next, ..]
        if (between.is_separator() || matches!(between.folded.as_str(), "to" | "and"))
            && is_number(&next.text))
}

/// "2nd", "3rd", "4th".
fn ordinal_number(folded: &str) -> Option<u32> {
    ["st", "nd", "rd", "th"]
        .iter()
        .find_map(|ending| folded.strip_suffix(ending))
        .and_then(small_number)
}

/// The episode told somewhere in `words`: "Episode 5", "E05", "الحلقة 5".
fn episode_in(words: &[Word]) -> Option<u32> {
    let next = words.iter().skip(1).map(Some).chain([None]);
    words.iter().zip(next).find_map(|(word, next)| {
        let digits = word
            .folded
            .strip_prefix("ep")
            .or_else(|| word.folded.strip_prefix('e'));
        digits
            .and_then(small_or_long_number)
            .or_else(|| next.and_then(|next| episode_number(word, next)))
    })
}

fn episode_number(word: &Word, next: &Word) -> Option<u32> {
    let is_word = matches!(word.folded.as_str(), "episode" | "ep" | "الحلقه" | "حلقه");
    is_word.then(|| small_or_long_number(&next.folded))?
}

/// Long-running shows count beyond a thousand.
fn small_or_long_number(digits: &str) -> Option<u32> {
    let is_number = (1..=4).contains(&digits.len()) && digits.bytes().all(|b| b.is_ascii_digit());
    is_number.then(|| digits.parse().ok().filter(|number| *number > 0))?
}

#[cfg(test)]
mod tests {
    use super::*;

    fn told(text: &str) -> Option<(usize, Option<u32>, Option<u32>)> {
        let words: Vec<Word> = text
            .split_whitespace()
            .map(|word| Word::new(word, false))
            .collect();
        told_place(&words).map(|told| (told.at, told.season, told.episode))
    }

    #[test]
    fn told_place_every_usual_form_is_read() {
        for (text, wanted) in [
            ("Sample S02E05", (1, Some(2), Some(5))),
            ("Sample S02 E05", (1, Some(2), Some(5))),
            ("Sample S2 Episode 5", (1, Some(2), Some(5))),
            ("Sample S01", (1, Some(1), None)),
            ("Sample S01-S03", (1, None, None)),
            ("Sample Season 2", (1, Some(2), None)),
            ("Sample Season 02: Ep 5", (1, Some(2), Some(5))),
            ("Sample Season 1-3", (1, None, None)),
            ("Sample Seasons 1 – 3", (1, None, None)),
            ("Sample Season 1 to 3", (1, None, None)),
            ("Sample Season 1 – Complete", (1, Some(1), None)),
            ("Sample 2nd Season", (1, Some(2), None)),
            ("Sample الموسم الثاني الحلقة 5", (1, Some(2), Some(5))),
            ("Sample الحلقة 1100", (1, None, Some(1100))),
            ("Sample Episode 12", (1, None, Some(12))),
            ("Sample 7x11", (1, Some(7), Some(11))),
        ] {
            assert_eq!(told(text), Some(wanted), "{text}");
        }
    }

    #[test]
    fn told_place_a_name_is_not_taken_for_one() {
        for text in [
            "Season of the Sample",
            "Sample Season",
            "Last Episode",
            "Sample S1m0ne",
            "Sample S.M.P.L",
            "S02E05",
            "Sample Season 2049",
            "Sample 2049",
            "",
        ] {
            assert_eq!(told(text), None, "{text}");
        }
    }
}
