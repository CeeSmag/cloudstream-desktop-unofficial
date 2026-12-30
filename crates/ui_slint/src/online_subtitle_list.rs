//! What the player's "Find subtitles online" list shows: per preferred language the files found, the
//! best first, or what became of the search. Pure, so every state can be tested.

use std::time::{Duration, Instant};

use online_subtitles::{RankedFile, SiteError, SiteTitle, TitleKind};
use player_api::Language;

/// What is known online for one language.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum LanguageSearch {
    Searching,
    Files(Vec<RankedFile>),
    /// The site knows several titles that could be this one, or none.
    UnsureTitle,
    /// No answer, and since when.
    Failed(SiteError, Instant),
}

impl LanguageSearch {
    /// How long the site has to be left alone still; zero when it may be asked again.
    pub(crate) fn wait_left(&self, now: Instant) -> Duration {
        match self {
            Self::Failed(SiteError::Wait { wait }, since) => {
                wait.saturating_sub(now.saturating_duration_since(*since))
            }
            _ => Duration::ZERO,
        }
    }
}

/// How far an online file is on its way to the screen.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum FileState {
    #[default]
    Offered,
    Loading,
    Added,
    Showing,
    Failed,
}

/// One line of the list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ListRow {
    /// A language's name, with how its search went.
    Language { name: &'static str, note: String },
    File {
        address: String,
        release: String,
        /// What to know about the file, in plain words.
        marks: String,
        /// Whether `marks` speaks against the file.
        is_doubtful: bool,
        state: FileState,
    },
}

/// The question or problem above the list.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) enum Message {
    #[default]
    None,
    /// No subtitle language is chosen; the list points to where that is done.
    NoLanguage,
    /// There is nothing to ask by: an episode without a number.
    NothingToAsk,
    /// These titles could be meant.
    WhichTitle(Vec<String>),
    UnknownTitle,
    /// The site could not be asked; `true` when another try makes sense now.
    Failed(String, bool),
}

/// Everything the list shows.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct ListView {
    pub(crate) rows: Vec<ListRow>,
    pub(crate) message: Message,
    pub(crate) is_searching: bool,
}

/// What the list is made of. `searches` is in the viewer's order; a language that was not asked for
/// yet is about to be.
pub(crate) struct ListFacts<'a> {
    pub(crate) searches: Vec<(Language, Option<&'a LanguageSearch>)>,
    pub(crate) titles: &'a [SiteTitle],
    pub(crate) can_ask: bool,
    pub(crate) state_of: &'a dyn Fn(&str) -> FileState,
    pub(crate) now: Instant,
}

/// The list for `facts`.
pub(crate) fn list_view(facts: &ListFacts<'_>) -> ListView {
    let only = |message| ListView {
        message,
        ..ListView::default()
    };
    if facts.searches.is_empty() {
        return only(Message::NoLanguage);
    }
    if !facts.can_ask {
        return only(Message::NothingToAsk);
    }
    let known = || facts.searches.iter().filter_map(|(_, search)| *search);
    if known().any(|search| *search == LanguageSearch::UnsureTitle) {
        return only(match facts.titles {
            [] => Message::UnknownTitle,
            titles => {
                Message::WhichTitle(titles.iter().map(|one| title_text(one, titles)).collect())
            }
        });
    }
    let mut rows = Vec::new();
    for (language, search) in &facts.searches {
        rows.push(ListRow::Language {
            name: language.name,
            note: search_note(*search),
        });
        if let Some(LanguageSearch::Files(files)) = search {
            rows.extend(files.iter().map(|file| file_row(file, facts.state_of)));
        }
    }
    ListView {
        rows,
        message: known()
            .find_map(|search| failure(search, facts.now))
            .unwrap_or_default(),
        is_searching: facts
            .searches
            .iter()
            .any(|(_, search)| matches!(search, None | Some(LanguageSearch::Searching))),
    }
}

fn search_note(search: Option<&LanguageSearch>) -> String {
    match search {
        None | Some(LanguageSearch::Searching) => "Searching…".to_owned(),
        Some(LanguageSearch::Files(files)) if files.is_empty() => "Nothing found".to_owned(),
        Some(LanguageSearch::Files(files)) => format!("{} found", files.len()),
        Some(LanguageSearch::UnsureTitle | LanguageSearch::Failed(..)) => "Not searched".to_owned(),
    }
}

fn failure(search: &LanguageSearch, now: Instant) -> Option<Message> {
    let LanguageSearch::Failed(error, _) = search else {
        return None;
    };
    let left = search.wait_left(now);
    if !left.is_zero() {
        let text = format!(
            "Online subtitles are taking a break. {}",
            try_again_text(left)
        );
        return Some(Message::Failed(text, false));
    }
    let text = match error {
        SiteError::Wait { .. } => "Online subtitles are ready again.",
        SiteError::Network { .. } => "thesubtitledb.org can't be reached.",
        SiteError::Status { .. } | SiteError::Unreadable { .. } | SiteError::Forbidden { .. } => {
            "thesubtitledb.org gave no usable answer."
        }
    };
    Some(Message::Failed(text.to_owned(), true))
}

/// "Try again in 12 minutes."
pub(crate) fn try_again_text(wait: Duration) -> String {
    match wait.as_secs().div_ceil(60) {
        0 | 1 => "Try again in a minute.".to_owned(),
        minutes => format!("Try again in {minutes} minutes."),
    }
}

/// "Sample Film (2010, film)"; with its name in its own language when another of `all` reads the same.
fn title_text(title: &SiteTitle, all: &[SiteTitle]) -> String {
    let kind = match title.kind {
        TitleKind::Film => "film",
        TitleKind::Series => "series",
    };
    let reads = |one: &SiteTitle| (one.name.clone(), one.year, one.kind);
    let is_double = all.iter().filter(|one| reads(one) == reads(title)).count() > 1;
    let mut other_names = title.other_names.iter();
    let name = match other_names.find(|other| **other != title.name) {
        Some(other) if is_double => format!("{} / {other}", title.name),
        _ => title.name.clone(),
    };
    match title.year {
        Some(year) => format!("{name} ({year}, {kind})"),
        None => format!("{name} ({kind})"),
    }
}

fn file_row(found: &RankedFile, state_of: &dyn Fn(&str) -> FileState) -> ListRow {
    let marks = found.marks;
    let fits = found.file.length_s.is_some();
    let mut notes: Vec<&str> = Vec::new();
    if marks.other_title {
        notes.push("Seems to be for another title or episode");
    } else if marks.other_version {
        notes.push("Made for another version");
    } else if fits {
        notes.push("Fits this video's length");
    }
    if marks.machine_made {
        notes.push("Machine-made");
    }
    if marks.hearing_impaired {
        notes.push("Hearing impaired");
    }
    notes.extend(found.file.region);
    ListRow::File {
        address: found.file.address.clone(),
        release: Some(found.file.release.trim())
            .filter(|release| !release.is_empty())
            .unwrap_or("Without a name")
            .to_owned(),
        marks: notes.join(" · "),
        is_doubtful: marks.other_title || marks.other_version || marks.machine_made,
        state: state_of(&found.file.address),
    }
}

#[cfg(test)]
#[path = "online_subtitle_list_tests.rs"]
mod tests;
