//! A player, a provider and a subtitle site in memory, for tests that open a video the way the app
//! does and look at what becomes of its subtitles.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use app_services::{Decoding, LinkHealth, PlaybackItem, PlaybackKind, SeekSupport};
use core_model::{PlayableLink, SubtitleTrack};
use online_subtitles::{OnlineSubtitles, SubtitleSite};
use playback_session::CheckedOpen;
use player_api::{
    find_language, Language, MediaTrack, PlaybackRequest, PlaybackState, PlaybackStatus,
    PlayerError, SoundCopy, SubtitleDelay, SubtitleSource, TimeRange, TrackKind, VideoPlayer,
};
use skip_times::ExternalIds;
use slint::{ComponentHandle, Model};
use subtitle_sync::{made_up_speech, Span};

use super::bridge_context::BridgeContext;
use super::event_dispatch::{apply_event_for_tests, drain_events};
use super::online_subtitle_shelf::{Files, ShelfSite};
use super::player_polling::poll_player;
use super::preference_callbacks::apply_player_language_preferences;
use super::session::DetailsTarget;
use super::stream_opening::open_session_ui;
use super::test_bridge::TestBridge;
use crate::request_tickets::Ticket;
use crate::ui_events::UiEvent;
use crate::{OnlineSubtitleItem, OnlineSubtitleList};

pub(crate) const VIDEO_MS: i64 = 5_400_000;
/// Longest wait for a worker thread.
pub(crate) const PATIENCE: Duration = Duration::from_secs(10);

pub(crate) fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

pub(crate) fn language(code: &str) -> Language {
    find_language(code).expect("a language")
}

/// What the player holds; it turns subtitles on by the rule of the real one (`player_mpv`): the
/// language liked best that is there, never against the viewer.
#[derive(Default)]
pub(crate) struct Played {
    pub(crate) files: Vec<SubtitleSource>,
    pub(crate) inside: Vec<MediaTrack>,
    pub(crate) shown: Option<i64>,
    pub(crate) has_viewer_chosen: bool,
    pub(crate) delay: SubtitleDelay,
    pub(crate) starts: usize,
    preferred: Vec<Language>,
    /// The next stream's own tracks.
    pub(crate) inside_next: Vec<MediaTrack>,
}

/// The id of the first file; the video's own tracks are numbered from 1.
const FIRST_FILE: i64 = 1_000;

impl Played {
    fn tracks(&self) -> Vec<MediaTrack> {
        let files = (FIRST_FILE..)
            .zip(&self.files)
            .map(|(id, file)| MediaTrack {
                id,
                kind: TrackKind::Subtitle,
                language: String::new(),
                title: file.language.clone(),
                selected: false,
                external: true,
            });
        let mut tracks: Vec<MediaTrack> = self.inside.iter().cloned().chain(files).collect();
        for track in &mut tracks {
            track.selected = self.shown == Some(track.id);
        }
        tracks
    }

    fn rank(&self, track: &MediaTrack) -> Option<usize> {
        self.preferred.iter().position(|l| track.is_language(l))
    }

    fn turn_on_the_best(&mut self) {
        if self.has_viewer_chosen {
            return;
        }
        let tracks = self.tracks();
        let ranked = |track: &MediaTrack| self.rank(track).unwrap_or(usize::MAX);
        let present = tracks
            .iter()
            .find(|t| t.selected)
            .map_or(usize::MAX, ranked);
        let best = tracks.iter().min_by_key(|track| ranked(track));
        if let Some(best) = best.filter(|best| ranked(best) < present) {
            self.shown = Some(best.id);
        }
    }
}

pub(crate) struct FilePlayer {
    played: Mutex<Played>,
    pub(crate) is_loaded: AtomicBool,
    /// What people say in the video.
    film: Vec<Span>,
    /// Lets a sync listen until it is stopped or this is taken back.
    pub(crate) is_sound_held: AtomicBool,
}

impl FilePlayer {
    pub(crate) fn played(&self) -> MutexGuard<'_, Played> {
        locked(&self.played)
    }
}

impl VideoPlayer for FilePlayer {
    fn play(&self, request: &PlaybackRequest) -> Result<(), PlayerError> {
        let mut played = self.played();
        played.files.clone_from(&request.subtitles);
        played.inside = std::mem::take(&mut played.inside_next);
        played.shown = None;
        played.has_viewer_chosen = false;
        played.starts += 1;
        played.turn_on_the_best();
        Ok(())
    }
    fn set_paused(&self, _: bool) -> Result<(), PlayerError> {
        Ok(())
    }
    fn seek_to(&self, _: i64) -> Result<(), PlayerError> {
        Ok(())
    }
    fn stop(&self) -> Result<(), PlayerError> {
        let mut played = self.played();
        *played = Played {
            preferred: std::mem::take(&mut played.preferred),
            ..Played::default()
        };
        Ok(())
    }
    fn status(&self) -> PlaybackStatus {
        if !self.is_loaded.load(Ordering::SeqCst) {
            return PlaybackStatus {
                state: PlaybackState::Loading,
                ..PlaybackStatus::default()
            };
        }
        PlaybackStatus {
            state: PlaybackState::Playing,
            position_ms: 1_000,
            duration_ms: VIDEO_MS,
            has_video: true,
            downloaded: vec![TimeRange {
                start_ms: 0,
                end_ms: 590_000,
            }],
            ..PlaybackStatus::default()
        }
    }
    fn tracks(&self) -> Vec<MediaTrack> {
        self.played().tracks()
    }
    fn select_track(&self, _: TrackKind, id: Option<i64>) -> Result<(), PlayerError> {
        let mut played = self.played();
        played.shown = id;
        played.has_viewer_chosen = true;
        Ok(())
    }
    fn add_subtitles(&self, subtitles: &[SubtitleSource]) {
        let mut played = self.played();
        for file in subtitles {
            if !played.files.iter().any(|known| known.url == file.url) {
                played.files.push(file.clone());
            }
        }
        played.turn_on_the_best();
    }
    fn set_preferred_subtitles(&self, languages: &[Language]) {
        self.played().preferred = languages.to_vec();
    }
    fn shown_subtitle_file(&self) -> Option<SubtitleSource> {
        let played = self.played();
        let at = usize::try_from(played.shown? - FIRST_FILE).ok()?;
        played.files.get(at).cloned()
    }
    fn show_subtitle_file(&self, file: &SubtitleSource) -> Result<(), PlayerError> {
        self.add_subtitles(std::slice::from_ref(file));
        let at = self.played().files.iter().position(|f| f.url == file.url);
        let at = i64::try_from(at.expect("it was added")).expect("few files");
        self.select_track(TrackKind::Subtitle, Some(FIRST_FILE + at))
    }
    fn set_subtitle_delay(&self, delay: SubtitleDelay) -> Result<(), PlayerError> {
        self.played().delay = delay;
        Ok(())
    }
    fn copy_sound(
        &self,
        _: i64,
        _: i64,
        keep_going: &dyn Fn() -> bool,
    ) -> Result<SoundCopy, PlayerError> {
        while self.is_sound_held.load(Ordering::SeqCst) {
            if !keep_going() {
                return Err(PlayerError::Unavailable("stopped".to_owned()));
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        Ok(SoundCopy {
            start_ms: 0,
            samples: made_up_speech(&self.film, 0, 590_000),
        })
    }
}

/// A short subtitle file that says `line`.
pub(crate) fn text_of(line: &str) -> String {
    format!("1\n00:00:01,000 --> 00:00:04,000\n{line}\n\n")
}

pub(crate) fn provided(lang: &str, url: &str) -> SubtitleTrack {
    SubtitleTrack {
        lang: lang.to_owned(),
        url: url.to_owned(),
        headers: None,
    }
}

pub(crate) struct OnlineRig {
    pub(crate) bridge: TestBridge,
    pub(crate) player: Arc<FilePlayer>,
    pub(crate) site: Arc<ShelfSite>,
}

impl OnlineRig {
    /// The title page of a film with an id is open, and `languages` are preferred.
    pub(crate) fn new(label: &str, languages: &[&str]) -> Self {
        Self::saying(label, languages, Vec::new())
    }

    /// The same, in a film in which people say `film`.
    pub(crate) fn saying(label: &str, languages: &[&str], film: Vec<Span>) -> Self {
        let site = Arc::new(ShelfSite::default());
        let player = Arc::new(FilePlayer {
            played: Mutex::default(),
            is_loaded: AtomicBool::new(true),
            film,
            is_sound_held: AtomicBool::new(false),
        });
        let as_site = || Arc::clone(&site) as Arc<dyn SubtitleSite>;
        // The downloads' own memory is not what is tested here.
        let files = Files(Arc::new(OnlineSubtitles::new(as_site())));
        let bridge = TestBridge::with_online_subtitles(
            label,
            Arc::clone(&player) as Arc<dyn VideoPlayer>,
            as_site(),
            Arc::new(files),
        );
        super::subtitle_timing::wire_subtitle_timing(&bridge.ctx, &bridge.ui);
        super::online_subtitle_panel::wire_online_subtitle_list(&bridge.ctx, &bridge.ui);
        let rig = Self {
            bridge,
            player,
            site,
        };
        rig.save_languages(languages);
        rig.show_title("https://p.test/film", "Movie", Some("tt1234567"));
        rig
    }

    pub(crate) fn ctx(&self) -> &BridgeContext {
        &self.bridge.ctx
    }

    pub(crate) fn list(&self) -> OnlineSubtitleList<'_> {
        self.bridge.ui.global::<OnlineSubtitleList>()
    }

    fn save_languages(&self, codes: &[&str]) -> Vec<Language> {
        let languages: Vec<Language> = codes.iter().map(|code| language(code)).collect();
        let settings = &self.ctx().services.settings;
        settings.set_preferred_subtitles(&languages).expect("saved");
        apply_player_language_preferences(&self.ctx().services);
        languages
    }

    /// Changes the preferred languages while the video is open, as the player's panel does.
    pub(crate) fn change_languages(&self, codes: &[&str]) {
        let languages = self.save_languages(codes);
        super::subtitle_language_change::apply_subtitle_language_change(self.ctx(), &languages);
    }

    /// The title page of `url` is shown.
    pub(crate) fn show_title(&self, url: &str, media_type: &str, imdb: Option<&str>) {
        self.ctx().session.borrow_mut().details = DetailsTarget {
            provider: "SampleCine".to_owned(),
            url: url.to_owned(),
            skip_ids: ExternalIds::new(imdb, None, None),
            media_type: media_type.to_owned(),
            year: Some(2010),
            ..DetailsTarget::default()
        };
    }

    pub(crate) fn item(&self, episode: Option<i32>) -> PlaybackItem {
        let url = self.ctx().session.borrow().details.url.clone();
        PlaybackItem {
            provider: "SampleCine".to_owned(),
            title: "Sample Film".to_owned(),
            media_key: format!("{url}#{episode:?}"),
            detail_url: url,
            poster_url: None,
            season: episode.map(|_| 1),
            episode,
            next_episode: None,
            kind: PlaybackKind::Title,
        }
    }

    /// Opens `item`; the provider is still searching.
    pub(crate) fn open(&self, item: &PlaybackItem) -> Ticket {
        open_session_ui(self.ctx(), item, "data", "Sample Film").2
    }

    fn event(&self, event: UiEvent) {
        apply_event_for_tests(self.ctx(), &self.bridge.ui, event);
    }

    /// The provider's search brings two sources and `subtitles`; the first source starts.
    pub(crate) fn start(&self, ticket: Ticket, subtitles: &[SubtitleTrack]) {
        self.bring(ticket, subtitles);
        self.event(UiEvent::OpenReady(ticket, 0));
        self.look();
    }

    /// The provider's search brings `subtitles`.
    pub(crate) fn bring(&self, ticket: Ticket, subtitles: &[SubtitleTrack]) {
        let source = |name: &str| {
            let link = PlayableLink {
                name: name.to_owned(),
                url: format!("https://host.test/{name}.mkv"),
                ..PlayableLink::default()
            };
            let health = LinkHealth::Working {
                size_bytes: None,
                subtitles: Vec::new(),
                seek: SeekSupport::Seekable,
                decoding: Decoding::GraphicsCard,
            };
            (link, Some(health))
        };
        let open = CheckedOpen {
            links: vec![
                source("Sample.Film.2010.1080p.WEB-DL.x264-GROUP"),
                source("Sample.Film.2010.720p.BluRay.x264-OTHER"),
            ],
            play_index: Some(0),
            subtitles: subtitles.to_vec(),
        };
        self.event(UiEvent::OpenUpdate(ticket, open));
    }

    /// The provider's search and all checks are over.
    pub(crate) fn finish(&self, ticket: Ticket) {
        self.event(UiEvent::OpenFinished(ticket));
        self.look();
    }

    /// Opens the film, and the provider has `subtitles` for it.
    pub(crate) fn play_film(&self, subtitles: &[SubtitleTrack]) -> Ticket {
        let ticket = self.open(&self.item(None));
        self.start(ticket, subtitles);
        self.finish(ticket);
        ticket
    }

    /// One look at the player, as the interface's clock makes it five times a second.
    pub(crate) fn look(&self) {
        drain_events(self.ctx(), &self.bridge.ui);
        poll_player(self.ctx(), &self.bridge.ui);
    }

    pub(crate) fn wait_until(&self, what: &str, is_so: impl Fn(&Self) -> bool) {
        let deadline = Instant::now() + PATIENCE;
        loop {
            self.look();
            if is_so(self) {
                return;
            }
            assert!(Instant::now() < deadline, "timed out waiting for {what}");
            std::thread::sleep(Duration::from_millis(3));
        }
    }

    /// Lets whatever still comes in arrive.
    pub(crate) fn settle(&self) {
        for _ in 0..30 {
            std::thread::sleep(Duration::from_millis(4));
            self.look();
        }
    }

    /// The Subtitles menu: label, flag and whether it is on.
    pub(crate) fn menu(&self) -> Vec<(String, String, bool)> {
        let rows = self.bridge.ui.get_subtitle_tracks();
        rows.iter()
            .map(|row| (row.label.into(), row.flag.into(), row.selected))
            .collect()
    }

    pub(crate) fn labels(&self) -> Vec<String> {
        self.menu().into_iter().map(|(label, _, _)| label).collect()
    }

    /// The label of the subtitle that is on.
    pub(crate) fn shown(&self) -> String {
        let on = self.menu().into_iter().find(|(_, _, is_on)| *is_on);
        on.map(|(label, _, _)| label).unwrap_or_default()
    }

    pub(crate) fn online_labels(&self) -> usize {
        let labels = self.labels();
        labels
            .iter()
            .filter(|label| label.contains("online"))
            .count()
    }

    /// Opens the list and waits until every language is answered.
    pub(crate) fn open_list(&self) {
        self.bridge
            .ui
            .set_player_open_panel(super::online_subtitle_panel::ONLINE_PANEL);
        self.list().invoke_opened();
        self.wait_until("the list", |rig| !rig.list().get_searching());
    }

    pub(crate) fn rows(&self) -> Vec<OnlineSubtitleItem> {
        self.list().get_rows().iter().collect()
    }

    /// Each line as "text: note", files with their state.
    pub(crate) fn row_texts(&self) -> Vec<String> {
        let line = |row: OnlineSubtitleItem| {
            let state = if row.state.is_empty() {
                String::new()
            } else {
                format!(" [{}]", row.state)
            };
            format!("{}: {}{state}", row.text, row.note)
        };
        self.rows().into_iter().map(line).collect()
    }

    pub(crate) fn state_of(&self, address: &str) -> String {
        let row = self.rows().into_iter().find(|row| row.address == address);
        row.map(|row| row.state.into()).unwrap_or_default()
    }

    pub(crate) fn popup(&self) -> String {
        self.bridge.ui.get_player_feedback().into()
    }
}
