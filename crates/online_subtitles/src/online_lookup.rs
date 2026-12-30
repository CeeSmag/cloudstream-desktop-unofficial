//! Answers "which subtitles are there for this video in this language?" with as few questions to
//! the site as possible.

use std::cell::Cell;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use crate::answer_memory::AnswerMemory;
use crate::download_memory::DownloadMemory;
use crate::file_ranking::{names_place, rank_files, PlayingVideo, RankedFile};
use crate::question_turn::QuestionTurn;
use crate::subtitle_site::{FileAnswer, FileRequest, MadeBy, SiteError, SiteTitle, SubtitleSite};
use crate::title_id::{IdService, TitleId};
use crate::title_match::{could_be, has_name, sure_match, years_around};
use crate::title_name::{clean_name, CleanName};
use crate::video_query::{LanguageCode, Place, TitleKind, VideoQuery};

/// Answers remembered in one run; one with a hundred files takes about 25 KB.
const MAX_ANSWERS: usize = 24;
/// Names whose title is remembered in one run.
const MAX_TITLES: usize = 32;
/// Titles offered when it is not sure which one is meant.
const MAX_CHOICES: usize = 5;
/// Titles whose other names are looked at when none of the found ones is called like the wanted one.
const MAX_CONFIRMED: usize = 2;

/// What was found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Found {
    /// The files that may suit, the best first; none when the site has none.
    Files(Vec<RankedFile>),
    /// It is not sure which title is meant; these could be it, the most likely first.
    UnsureTitle(Vec<SiteTitle>),
}

/// Why nothing could be found out.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum FindError {
    /// Nobody wants the answer any more.
    #[error("stopped: the answer is no longer wanted")]
    Stopped,
    /// The site gave none.
    #[error(transparent)]
    Site(#[from] SiteError),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct NameKey {
    name: String,
    year: Option<i32>,
    kind: TitleKind,
}

#[derive(Debug, Clone)]
enum WhichTitle {
    Sure(TitleId),
    Unsure(Vec<SiteTitle>),
}

/// Finds subtitles on one site and remembers the answers of this run.
pub struct OnlineSubtitles {
    site: Arc<dyn SubtitleSite>,
    turn: QuestionTurn,
    answers: Mutex<AnswerMemory<FileRequest, FileAnswer>>,
    titles: Mutex<AnswerMemory<NameKey, WhichTitle>>,
    downloads: Mutex<DownloadMemory>,
}

fn locked<T>(memory: &Mutex<T>) -> MutexGuard<'_, T> {
    memory.lock().unwrap_or_else(PoisonError::into_inner)
}

impl OnlineSubtitles {
    /// Asks `site`.
    pub fn new(site: Arc<dyn SubtitleSite>) -> Self {
        Self {
            site,
            turn: QuestionTurn::default(),
            answers: Mutex::new(AnswerMemory::new(MAX_ANSWERS)),
            titles: Mutex::new(AnswerMemory::new(MAX_TITLES)),
            downloads: Mutex::default(),
        }
    }

    /// The files for `query` in `language`, those that suit `video` first. Waits for the network;
    /// `keep_going` is asked before every request. One question is answered at a time.
    #[tracing::instrument(level = "debug", skip_all, fields(%language, place = ?query.place))]
    pub fn find(
        &self,
        query: &VideoQuery,
        language: LanguageCode,
        video: &PlayingVideo,
        keep_going: &dyn Fn() -> bool,
    ) -> Result<Found, FindError> {
        let question = Question {
            of: self,
            query,
            language,
            video,
            keep_going,
            requests: Cell::new(0),
        };
        let _turn = self.turn.take();
        let result = question.answer();
        question.log(&result);
        result
    }

    /// Whether `address` is a file of the site, which only [`Self::download`] may fetch.
    pub fn owns(&self, address: &str) -> bool {
        self.site.owns(address)
    }

    /// How long downloads have to wait, when the site wants to be left alone.
    pub fn download_wait(&self) -> Option<Duration> {
        self.site.download_wait()
    }

    /// Downloads a file, or gives back what was downloaded earlier in this run.
    pub fn download(&self, address: &str) -> Result<Vec<u8>, SiteError> {
        if let Some(known) = locked(&self.downloads).get(address) {
            tracing::debug!("online subtitle file is still known from earlier");
            return Ok(known);
        }
        let body = self.site.download(address)?;
        locked(&self.downloads).put(address, &body);
        Ok(body)
    }
}

/// One call of [`OnlineSubtitles::find`].
struct Question<'a> {
    of: &'a OnlineSubtitles,
    query: &'a VideoQuery,
    language: LanguageCode,
    video: &'a PlayingVideo,
    keep_going: &'a dyn Fn() -> bool,
    requests: Cell<u32>,
}

impl Question<'_> {
    fn answer(&self) -> Result<Found, FindError> {
        let name = clean_name(&self.query.name, self.query.year);
        let place = self.query.place.in_named_season(name.season);
        let mut is_known = false;
        for id in &self.query.ids {
            let is_mal = id.service() == IdService::Mal;
            let place = if is_mal { self.query.place } else { place };
            let Some(files) = self.files_by_id(id, place)? else {
                continue;
            };
            // Another id leads to the same files, except that anime is numbered apart there.
            if !files.is_empty() || !is_mal {
                return Ok(Found::Files(files));
            }
            is_known = true;
        }
        if is_known {
            return Ok(Found::Files(Vec::new()));
        }
        match self.which_title(name, place)? {
            WhichTitle::Sure(id) => {
                let files = self.files_by_id(&id, place)?;
                Ok(Found::Files(files.unwrap_or_default()))
            }
            WhichTitle::Unsure(titles) => Ok(Found::UnsureTitle(titles)),
        }
    }

    /// The files of `place` in the title `id`; `None` when the site does not know it, or knows a
    /// film where a series is wanted (or the other way round).
    fn files_by_id(
        &self,
        id: &TitleId,
        place: Place,
    ) -> Result<Option<Vec<RankedFile>>, FindError> {
        let answer = self.files(id, place, MadeBy::People)?;
        let is_other_kind = answer
            .title
            .as_ref()
            .is_some_and(|title| title.kind != place.kind());
        if !answer.is_title_known || (is_other_kind && id.service() != IdService::Mal) {
            return Ok(None);
        }
        let mut files = rank_files(&answer.files, place, self.video);
        if let (true, Some(before)) = (answer.files.is_empty(), place.before()) {
            // Two episodes shown as one are often filed under the first of them only.
            let mut both = self.files(id, before, MadeBy::People)?.files;
            both.retain(|file| names_place(file, place));
            files = rank_files(&both, place, self.video);
        }
        if files.is_empty() {
            let machine_made = self.files(id, place, MadeBy::Machines)?;
            files = rank_files(&machine_made.files, place, self.video);
        }
        Ok(Some(files))
    }

    /// Finds the title by its name. Only a sure match is taken; subtitles of another film would be
    /// worse than none.
    fn which_title(&self, name: CleanName, place: Place) -> Result<WhichTitle, FindError> {
        let key = NameKey {
            name: name.name.clone(),
            year: name.year,
            kind: place.kind(),
        };
        if let Some(known) = locked(&self.of.titles).get(&key) {
            return Ok(known);
        }
        let decided = self.search_title(&name, place)?;
        locked(&self.of.titles).put(key, decided.clone());
        Ok(decided)
    }

    fn search_title(&self, name: &CleanName, place: Place) -> Result<WhichTitle, FindError> {
        if name.name.is_empty() {
            return Ok(WhichTitle::Unsure(Vec::new()));
        }
        let kind = place.kind();
        let years = name.year.map(years_around);
        let mut found = self.titles(name, kind, years)?;
        if let Some(sure) = sure_match(&found, name, kind) {
            return Ok(WhichTitle::Sure(sure.id.clone()));
        }
        // Several of that name stay a choice; none of that name may be called so in the provider's
        // language, which only the title's own page tells.
        let is_named = found
            .iter()
            .any(|title| could_be(title, name, kind) && has_name(title, name));
        if !is_named {
            if let Some(sure) = self.confirmed_by_other_names(&found, name, place)? {
                return Ok(WhichTitle::Sure(sure));
            }
        }
        if found.is_empty() && years.is_some() {
            found = self.titles(name, kind, None)?;
        }
        found.truncate(MAX_CHOICES);
        Ok(WhichTitle::Unsure(found))
    }

    /// The only one of the first few titles that has the wanted name in some language.
    fn confirmed_by_other_names(
        &self,
        found: &[SiteTitle],
        name: &CleanName,
        place: Place,
    ) -> Result<Option<TitleId>, FindError> {
        let kind = place.kind();
        let mut confirmed = Vec::new();
        for title in found
            .iter()
            .filter(|title| could_be(title, name, kind))
            .take(MAX_CONFIRMED)
        {
            // The same request brings the files, which are wanted next if this is the title.
            let page = self.files(&title.id, place, MadeBy::People)?.title;
            if page.is_some_and(|page| could_be(&page, name, kind) && has_name(&page, name)) {
                confirmed.push(title.id.clone());
            }
        }
        Ok(confirmed.pop().filter(|_| confirmed.is_empty()))
    }

    fn files(&self, id: &TitleId, place: Place, made_by: MadeBy) -> Result<FileAnswer, FindError> {
        let request = FileRequest {
            title: id.clone(),
            place,
            language: self.language,
            made_by,
        };
        if let Some(known) = locked(&self.of.answers).get(&request) {
            return Ok(known);
        }
        self.before_request()?;
        let answer = self.of.site.find_files(&request)?;
        locked(&self.of.answers).put(request, answer.clone());
        Ok(answer)
    }

    fn titles(
        &self,
        name: &CleanName,
        kind: TitleKind,
        years: Option<(i32, i32)>,
    ) -> Result<Vec<SiteTitle>, FindError> {
        self.before_request()?;
        Ok(self.of.site.find_titles(&name.name, kind, years)?)
    }

    fn before_request(&self) -> Result<(), FindError> {
        if !(self.keep_going)() {
            return Err(FindError::Stopped);
        }
        self.requests.set(self.requests.get() + 1);
        Ok(())
    }

    /// One short line per search that asked the site; an answer from memory is only a detail.
    fn log(&self, result: &Result<Found, FindError>) {
        let (site, language, requests) = (self.of.site.name(), self.language, self.requests.get());
        match result {
            Ok(_) if requests == 0 => {
                tracing::debug!(%language, "online subtitles are still known")
            }
            Ok(Found::Files(files)) => {
                let suiting = files.iter().filter(|one| !one.marks.other_version).count();
                let files = files.len();
                tracing::info!(site, %language, files, suiting, requests, "online subtitles looked up");
            }
            Ok(Found::UnsureTitle(titles)) => {
                let titles = titles.len();
                tracing::info!(site, %language, titles, requests, "online subtitles: title not sure");
            }
            Err(FindError::Stopped) => tracing::debug!("online subtitles are no longer wanted"),
            Err(FindError::Site(error @ SiteError::Wait { .. })) => {
                tracing::info!(site, %error, "online subtitles were not looked up");
            }
            Err(FindError::Site(error)) => {
                tracing::warn!(site, %error, "online subtitles could not be looked up");
            }
        }
    }
}

#[cfg(test)]
#[path = "online_lookup_race_tests.rs"]
mod race_tests;
#[cfg(test)]
#[path = "online_lookup_tests.rs"]
mod tests;
