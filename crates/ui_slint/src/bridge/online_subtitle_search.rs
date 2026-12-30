//! Looks for the open video's subtitles online: by itself for the preferred languages that have
//! none, and for all of them when the viewer opens the list (`online_subtitle_panel`).
//!
//! What is found goes the way of a provider's files (`subtitle_delivery`), so turning on by itself,
//! delay, sync and the menus treat both alike. The questions run on one worker thread per search;
//! leaving the video, or playing another source of it, ends them and drops their answers.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use app_services::PlaybackKind;
use core_model::SubtitleTrack;
use online_subtitles::{
    automatic_picks, FindError, Found, OnlineSubtitles, PlayingVideo, RankedFile, SiteTitle,
    VideoQuery,
};
use playback_session::matches_subtitle_label;
use player_api::{Language, MediaTrack, PlaybackState, PlaybackStatus};

use crate::background_work::{spawn_work, UiSender};
use crate::missing_subtitles::{decide, has_track_inside, LanguageFacts};
use crate::online_subtitle_list::{FileState, LanguageSearch, ListView};
use crate::online_subtitle_query::{
    language_code, may_ask_unasked, playing_video, query_for, OpenTitle,
};
use crate::online_subtitle_text::track_label;
use crate::request_tickets::{RequestKind, Ticket};
use crate::ui_events::{ReadySubtitleEvent, UiEvent};

use super::bridge_context::BridgeContext;
use super::session::Session;
use super::subtitle_online_setting::finds_by_itself;

/// What the search in one language came to.
#[derive(Debug)]
pub(crate) struct OnlineAnswer {
    pub(crate) language: Language,
    pub(crate) result: Result<Found, FindError>,
}

/// Whether the playing stream still has to be looked at for missing languages.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum Watch {
    #[default]
    Off,
    /// The stream loads.
    Loading,
    Playing {
        since: Instant,
    },
}

/// The question that runs for the open video.
struct Asked {
    ticket: Ticket,
    keep_going: Arc<AtomicBool>,
}

/// The title the viewer said it is.
struct ChosenTitle {
    provider: String,
    detail_url: String,
    title: SiteTitle,
}

/// Everything about online subtitles of the open video.
#[derive(Default)]
pub(crate) struct OnlineSearch {
    watch: Watch,
    asked: Option<Asked>,
    languages: Vec<(Language, LanguageSearch)>,
    /// The titles to choose from while it is not sure which one it is.
    titles: Vec<SiteTitle>,
    /// Kept while the title is open, for its other episodes.
    chosen_title: Option<ChosenTitle>,
    /// Languages the automatic way has taken care of, whatever came of it.
    looked_for: HashSet<&'static str>,
    /// Those of them whose best files are still to be added.
    wanted: HashSet<&'static str>,
    /// Online files that are ready: their address and the local track.
    ready: HashMap<String, SubtitleTrack>,
    /// Addresses of the online files that did not load.
    failed: HashSet<String>,
    /// The file the viewer chose, until it is there.
    choice: Option<SubtitleTrack>,
    /// What the list shows, so that it is only rebuilt when something changed.
    pub(super) shown: Option<ListView>,
}

impl OnlineSearch {
    pub(crate) fn search_in(&self, language: &Language) -> Option<&LanguageSearch> {
        let known = self.languages.iter().find(|(known, _)| known == language);
        known.map(|(_, search)| search)
    }

    fn set_search(&mut self, language: Language, search: LanguageSearch) {
        self.languages.retain(|(known, _)| *known != language);
        self.languages.push((language, search));
    }

    /// Whether files are being looked for without the viewer having asked.
    pub(crate) fn is_finding_missing(&self) -> bool {
        self.languages.iter().any(|(language, search)| {
            *search == LanguageSearch::Searching && self.wanted.contains(language.name)
        })
    }

    pub(crate) fn titles(&self) -> &[SiteTitle] {
        &self.titles
    }

    pub(crate) fn ready_file(&self, address: &str) -> Option<&SubtitleTrack> {
        self.ready.get(address)
    }

    /// How far the file at `address` is; `showing` is the local file on the screen.
    pub(crate) fn state_of(&self, address: &str, showing: Option<&str>) -> FileState {
        let is_chosen = self
            .choice
            .as_ref()
            .is_some_and(|track| track.url == address);
        match self.ready.get(address) {
            Some(track) if showing == Some(track.url.as_str()) => FileState::Showing,
            Some(_) => FileState::Added,
            None if is_chosen => FileState::Loading,
            None if self.failed.contains(address) => FileState::Failed,
            None => FileState::Offered,
        }
    }

    /// Notes an online file that is there now; `true` when the viewer waits for it.
    pub(crate) fn note_ready(&mut self, ready: &ReadySubtitleEvent) -> bool {
        self.failed.remove(&ready.remote_url);
        self.ready
            .insert(ready.remote_url.clone(), ready.track.clone());
        self.take_choice(&ready.remote_url)
    }

    /// Notes an online file that will not come; `true` when the viewer waits for it.
    pub(crate) fn note_failed(&mut self, address: &str) -> bool {
        self.failed.insert(address.to_owned());
        self.take_choice(address)
    }

    fn take_choice(&mut self, address: &str) -> bool {
        self.choice.take_if(|track| track.url == address).is_some()
    }

    /// Searches that failed may be tried again, unless the site wants to be left alone still.
    pub(crate) fn forget_failures(&mut self, now: Instant) {
        self.languages.retain(|(_, search)| {
            !matches!(search, LanguageSearch::Failed(..)) || !search.wait_left(now).is_zero()
        });
    }

    /// The track of the file at `address`, if it was found.
    fn found_track(&self, address: &str) -> Option<SubtitleTrack> {
        self.languages.iter().find_map(|(language, search)| {
            let LanguageSearch::Files(files) = search else {
                return None;
            };
            let found = files.iter().find(|found| found.file.address == address)?;
            Some(online_track(language, found))
        })
    }

    /// Ends the question that runs, and forgets answers that were ordered for another source.
    fn stop_asking(&mut self) {
        if let Some(asked) = self.asked.take() {
            asked.keep_going.store(false, Ordering::SeqCst);
        }
        self.languages.clear();
        self.titles.clear();
        self.wanted.clear();
    }

    fn look_again(&mut self) {
        self.watch = Watch::Loading;
        self.looked_for.clear();
    }

    /// How long the stream has been playing, from the first look at it on.
    fn playing_for(&mut self, now: Instant) -> Option<Duration> {
        match self.watch {
            Watch::Off => None,
            Watch::Loading => {
                self.watch = Watch::Playing { since: now };
                Some(Duration::ZERO)
            }
            Watch::Playing { since } => Some(now.saturating_duration_since(since)),
        }
    }

    fn chosen_for(&self, provider: &str, detail_url: &str) -> Option<&SiteTitle> {
        self.chosen_title
            .as_ref()
            .filter(|chosen| chosen.provider == provider && chosen.detail_url == detail_url)
            .map(|chosen| &chosen.title)
    }

    /// The title page was closed: what the viewer said about it is over.
    pub(crate) fn forget_title(&mut self) {
        self.chosen_title = None;
    }
}

impl Session {
    /// The video was left or another one opens: nothing found for it is wanted any more. The title
    /// the viewer chose stays, for the next episode.
    pub(crate) fn forget_online_subtitles(&mut self) {
        self.tickets.cancel(RequestKind::OnlineSubtitles);
        self.online.stop_asking();
        self.online = OnlineSearch {
            chosen_title: self.online.chosen_title.take(),
            ..OnlineSearch::default()
        };
    }

    /// Another source of the video starts: it may lack other languages, and other files suit it.
    pub(crate) fn look_for_subtitles_of_new_stream(&mut self) {
        self.tickets.cancel(RequestKind::OnlineSubtitles);
        self.online.stop_asking();
        self.online.look_again();
    }

    /// The downloads were started anew (other languages, refreshed sources), so files that were on
    /// their way are not any more.
    pub(crate) fn look_for_subtitles_again(&mut self) {
        self.online.look_again();
        if let (Some(delivery), Some(choice)) = (&self.subtitle_delivery, &self.online.choice) {
            delivery.submit_chosen(choice);
        }
    }

    /// Downloads the file at `address`, to be turned on when it is there.
    pub(crate) fn fetch_chosen_file(&mut self, address: &str) {
        let track = self.online.found_track(address);
        let (Some(track), Some(delivery)) = (track, &self.subtitle_delivery) else {
            return;
        };
        self.online.failed.remove(address);
        delivery.submit_chosen(&track);
        self.online.choice = Some(track);
    }

    /// The viewer says the video is the title `at` of those that were offered.
    pub(crate) fn choose_title(&mut self, at: usize) {
        let (Some(item), Some(title)) = (&self.target, self.online.titles.get(at)) else {
            return;
        };
        self.online.chosen_title = Some(ChosenTitle {
            provider: item.provider.clone(),
            detail_url: item.detail_url.clone(),
            title: title.clone(),
        });
        self.look_for_subtitles_of_new_stream();
    }

    /// It was not that title after all.
    pub(crate) fn unchoose_title(&mut self) {
        self.online.forget_title();
        self.look_for_subtitles_of_new_stream();
    }

    /// The name of the title the viewer chose for the open video.
    pub(crate) fn chosen_title_name(&self) -> Option<String> {
        let item = self.target.as_ref()?;
        let title = self.online.chosen_for(&item.provider, &item.detail_url)?;
        Some(title.name.clone())
    }

    /// The preferred languages the video has no subtitle in, once that is certain enough.
    fn missing_languages(&mut self, tracks: &[MediaTrack], now: Instant) -> Vec<Language> {
        let Some(playing_for) = self.online.playing_for(now) else {
            return Vec::new();
        };
        let is_title = self
            .target
            .as_ref()
            .is_some_and(|item| item.kind == PlaybackKind::Title);
        let Some(delivery) = self.subtitle_delivery.as_ref().filter(|_| is_title) else {
            self.online.watch = Watch::Off;
            return Vec::new();
        };
        let languages = delivery.languages().to_vec();
        let facts: Vec<LanguageFacts> = languages
            .iter()
            .map(|language| LanguageFacts {
                is_there: self.online.looked_for.contains(language.name)
                    || self.has_ready_file(language)
                    || has_track_inside(tracks, language),
                is_coming: delivery.has_files_of(language),
            })
            .collect();
        let decision = decide(&facts, !self.sources_searching, playing_for);
        if decision.is_final {
            self.online.watch = Watch::Off;
        }
        let chosen = decision.missing.iter();
        chosen
            .filter_map(|at| languages.get(*at).copied())
            .collect()
    }

    fn has_ready_file(&self, language: &Language) -> bool {
        self.ready_subtitles
            .iter()
            .any(|track| matches_subtitle_label(&track.lang, language))
    }

    /// Hands the best files of `language` to the downloads if the automatic way waits for them.
    fn add_wanted_files(&mut self, language: &Language) {
        let is_answered = self
            .online
            .search_in(language)
            .is_some_and(|search| *search != LanguageSearch::Searching);
        if !is_answered || !self.online.wanted.remove(language.name) {
            return;
        }
        let Some(LanguageSearch::Files(files)) = self.online.search_in(language) else {
            return;
        };
        let tracks: Vec<SubtitleTrack> = automatic_picks(files)
            .iter()
            .map(|found| online_track(language, found))
            .collect();
        // The provider's own file may have come while the site was asked.
        if tracks.is_empty() || self.has_ready_file(language) {
            return;
        }
        tracing::debug!(
            language = language.name,
            files = tracks.len(),
            "adding subtitles found online"
        );
        if let Some(delivery) = &self.subtitle_delivery {
            delivery.submit_online(&tracks);
        }
    }
}

/// The file as the downloads and the menus know it.
pub(crate) fn online_track(language: &Language, found: &RankedFile) -> SubtitleTrack {
    SubtitleTrack {
        lang: track_label(language, found),
        url: found.file.address.clone(),
        headers: None,
    }
}

/// Looks at the playing stream, a few times a second, until every preferred language has a subtitle
/// or was looked for.
pub(crate) fn find_missing_subtitles(
    ctx: &BridgeContext,
    status: &PlaybackStatus,
    tracks: &[MediaTrack],
) {
    if !is_loaded(status) {
        return;
    }
    let missing = {
        let mut session = ctx.session.borrow_mut();
        session.missing_languages(tracks, Instant::now())
    };
    if missing.is_empty() {
        return;
    }
    let question = question(ctx, status.duration_ms).filter(|question| question.may_ask_unasked);
    let Some(question) = question.filter(|_| finds_by_itself(ctx)) else {
        ctx.session.borrow_mut().online.watch = Watch::Off;
        return;
    };
    let names: Vec<&str> = missing.iter().map(|language| language.name).collect();
    tracing::debug!(?names, "the video has no subtitles in these languages");
    {
        let mut session = ctx.session.borrow_mut();
        for language in &missing {
            session.online.looked_for.insert(language.name);
            session.online.wanted.insert(language.name);
        }
    }
    ask(ctx, question, &missing);
    let mut session = ctx.session.borrow_mut();
    for language in &missing {
        session.add_wanted_files(language);
    }
}

/// Asks for every preferred language, because the viewer looks at the list. Languages that were
/// asked for are not asked for again.
pub(crate) fn search_all_languages(ctx: &BridgeContext) {
    let languages = {
        let session = ctx.session.borrow();
        let delivery = session.subtitle_delivery.as_ref();
        let mut languages =
            delivery.map_or_else(Vec::new, |delivery| delivery.languages().to_vec());
        languages.retain(|language| session.online.search_in(language).is_none());
        languages
    };
    let Some(playback) = ctx
        .services
        .playback
        .as_ref()
        .filter(|_| !languages.is_empty())
    else {
        return;
    };
    let status = playback.status();
    if !is_loaded(&status) {
        return;
    }
    if let Some(question) = question(ctx, status.duration_ms) {
        ask(ctx, question, &languages);
    }
}

/// Whether there is anything to ask the site by.
pub(crate) fn can_ask(ctx: &BridgeContext) -> bool {
    question(ctx, 0).is_some()
}

/// Once the video is loaded its length and its own tracks are known.
fn is_loaded(status: &PlaybackStatus) -> bool {
    matches!(status.state, PlaybackState::Playing | PlaybackState::Paused)
        && (status.duration_ms > 0 || status.position_ms > 0)
}

/// What to ask the site about the open video.
struct Question {
    query: VideoQuery,
    playing: PlayingVideo,
    may_ask_unasked: bool,
}

fn question(ctx: &BridgeContext, duration_ms: i64) -> Option<Question> {
    let session = ctx.session.borrow();
    let item = session.target.as_ref()?;
    let details = Some(&session.details)
        .filter(|details| details.provider == item.provider && details.url == item.detail_url);
    let title = OpenTitle {
        ids: details.map(|details| &details.skip_ids),
        name: &item.title,
        year: details.and_then(|details| details.year),
        media_type: details.map_or("", |details| &details.media_type),
        episodes: session.episodes.len(),
        season: item.season,
        episode: item.episode,
    };
    let mut query = query_for(&title)?;
    let mut may_ask_unasked = may_ask_unasked(&title, &query);
    if let Some(chosen) = session.online.chosen_for(&item.provider, &item.detail_url) {
        query.ids = vec![chosen.id.clone()];
        may_ask_unasked = true;
    }
    Some(Question {
        query,
        playing: playing_video(session.links.get(session.selected), duration_ms),
        may_ask_unasked,
    })
}

/// Asks the site for those of `languages` that were not asked for yet.
fn ask(ctx: &BridgeContext, question: Question, languages: &[Language]) {
    let mut session = ctx.session.borrow_mut();
    let session = &mut *session;
    let mut new = languages.to_vec();
    new.retain(|language| session.online.search_in(language).is_none());
    if new.is_empty() {
        return;
    }
    for language in &new {
        session
            .online
            .set_search(*language, LanguageSearch::Searching);
    }
    let tickets = &mut session.tickets;
    let asked = session.online.asked.get_or_insert_with(|| Asked {
        ticket: tickets.issue(RequestKind::OnlineSubtitles),
        keep_going: Arc::new(AtomicBool::new(true)),
    });
    let job = SearchJob {
        site: Arc::clone(&ctx.services.online_subtitles),
        question,
        languages: new,
        ticket: asked.ticket,
        keep_going: Arc::clone(&asked.keep_going),
        sender: ctx.sender(),
    };
    spawn_work("online-subtitles", move || job.run());
}

struct SearchJob {
    site: Arc<OnlineSubtitles>,
    question: Question,
    languages: Vec<Language>,
    ticket: Ticket,
    keep_going: Arc<AtomicBool>,
    sender: UiSender,
}

impl SearchJob {
    fn run(self) {
        let Question { query, playing, .. } = &self.question;
        let keep_going = || self.keep_going.load(Ordering::SeqCst);
        for language in &self.languages {
            let result = match language_code(language) {
                Some(code) => self.site.find(query, code, playing, &keep_going),
                None => Ok(Found::Files(Vec::new())),
            };
            if result == Err(FindError::Stopped) {
                return;
            }
            let answer = OnlineAnswer {
                language: *language,
                result,
            };
            let event = UiEvent::OnlineSubtitlesFound(self.ticket, Box::new(answer));
            self.sender.send(event);
        }
    }
}

/// Keeps an answer, and adds the best files if they were looked for because none was there.
pub(crate) fn take_answer(ctx: &BridgeContext, answer: OnlineAnswer) {
    let OnlineAnswer { language, result } = answer;
    let mut session = ctx.session.borrow_mut();
    let search = match result {
        Ok(Found::Files(files)) => LanguageSearch::Files(files),
        Ok(Found::UnsureTitle(titles)) => {
            session.online.titles = titles;
            LanguageSearch::UnsureTitle
        }
        Err(FindError::Stopped) => return,
        Err(FindError::Site(error)) => LanguageSearch::Failed(error, Instant::now()),
    };
    session.online.set_search(language, search);
    session.add_wanted_files(&language);
}

#[cfg(test)]
#[path = "online_subtitle_search_tests.rs"]
mod tests;
