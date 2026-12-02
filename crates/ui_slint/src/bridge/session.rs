//! State the UI thread keeps between callbacks.

use app_services::{LinkHealth, PlaybackItem, SeekSupport};
use playback_session::{LiveSources, LoadFocus, OpenControl};

use crate::browse_filters::BrowseFilters;
use crate::click_sorter::ClickSorter;
use crate::cursor_policy::CursorPolicy;
use crate::focus_grid::FocusGrid;
use crate::playback_watch::{PlaybackWatch, SourceCheck};
use crate::repository_discovery::RepositoryDiscovery;
use crate::seek_scheduler::SeekScheduler;
use crate::source_menu::SourceFilter;

use super::focus_screens::FocusScreen;
use super::home_expanded::ExpandedShelfState;
use super::home_loading::HomeShelf;
use super::home_preview::HomePreviewState;
use super::live_guide::LiveGuideState;
use super::player_timeline::Timeline;
use super::plugin_settings_dialog::PluginSettingsState;
use super::plugin_settings_surface::PluginSettingsSurfaceState;
use super::security_dialog::PendingTrustAction;
use super::subtitle_delivery::SubtitleDeliveryHandle;
use super::webview_dialog::WebViewSession;
use crate::request_tickets::{RequestKind, RequestTickets};
use crate::ui_events::EpisodeRow;

/// The title page and the opening video on screen right now.
#[derive(Default)]
pub(crate) struct Session {
    pub(crate) control: OpenControl,
    pub(crate) live: LiveSources,
    pub(crate) links: Vec<core_model::PlayableLink>,
    /// Downloaded, normalized local subtitle files ready to pass to mpv.
    pub(crate) ready_subtitles: Vec<core_model::SubtitleTrack>,
    /// Remote URLs already delivered as ready local subtitles (dedup across refresh).
    pub(crate) delivered_subtitle_urls: std::collections::HashSet<String>,
    /// Union of provider-advertised subtitles for the open title (preserved across refresh).
    pub(crate) provider_subtitles: Vec<core_model::SubtitleTrack>,
    /// Background downloader/normalizer for the open video's external subtitles; `None` while no
    /// video is open or when the viewer chose no subtitle language (downloads are off then).
    pub(crate) subtitle_delivery: Option<SubtitleDeliveryHandle>,
    /// The ticket of the video being opened or played (its open or latest refresh), until it is
    /// closed; a restarted subtitle delivery reuses it so its files reach the same video.
    pub(crate) open_ticket: Option<crate::request_tickets::Ticket>,
    /// True while initial open or Refresh Sources is still searching/checking streams.
    pub(crate) sources_loading: bool,
    /// True while the provider's link/subtitle search has not finished yet.
    pub(crate) sources_searching: bool,
    /// True when the active background source pass was triggered by Refresh Sources.
    pub(crate) sources_refreshing: bool,
    /// User-selected resource focus while sources/subtitles are loading (Auto / Sources / Subtitles).
    pub(crate) load_focus: LoadFocus,
    pub(crate) selected: usize,
    /// The source the viewer picked that would start the video over, until they answer.
    pub(crate) start_over: Option<super::start_over_confirm::PendingStartOver>,
    pub(crate) target: Option<PlaybackItem>,
    pub(crate) episode_data: String,
    pub(crate) details: DetailsTarget,
    pub(crate) last_frame: u64,
    /// The track menus on screen (audio, subtitles), so they are rebuilt only when they change.
    pub(crate) shown_tracks: Vec<player_api::MediaTrack>,
    /// The playing stream's chapters, skip parts and skip button.
    pub(crate) timeline: Timeline,
    /// The arrow keys' jumps, spaced out against rate limits.
    pub(crate) seeks: SeekScheduler,
    /// Wheel movement that has not made a whole percent of volume yet.
    pub(crate) wheel_carry: f32,
    /// A click on the video that may still turn into a double click.
    pub(crate) clicks: ClickSorter,
    /// Whether the mouse pointer is hidden (while the player has hidden its controls).
    pub(crate) cursor: CursorPolicy,
    /// The size the player renders at (physical pixels).
    pub(crate) surface_size: (u32, u32),
    pub(crate) tickets: RequestTickets,
    /// The Home shelves of the active provider, with their paging metadata.
    pub(crate) home_shelves: Vec<HomeShelf>,
    /// Featured title preview carousel at the top of Home.
    pub(crate) home_preview: HomePreviewState,
    /// The live guide shown instead of the shelves for a live-channel provider.
    pub(crate) live_guide: LiveGuideState,
    /// Currently expanded Home shelf, if any.
    pub(crate) home_expanded: Option<ExpandedShelfState>,
    /// The TMDB titles Browse shows, in the grid's order.
    pub(crate) browse_items: Vec<app_services::BrowseItem>,
    /// Unfiltered last search results, so toggling the Sub/Dub search filter updates immediately.
    pub(crate) last_search: Option<super::title_search::SearchSummary>,
    /// What Browse shows, and the last page loaded with the number of pages.
    pub(crate) browse_filters: BrowseFilters,
    pub(crate) browse_page: (u32, u32),
    /// The episodes of the title page's shown language group, in the provider's order (all
    /// seasons). Play, next and previous episode walk this list.
    pub(crate) episodes: Vec<EpisodeRow>,
    /// Every episode of every language group, in the provider's order.
    pub(crate) all_episodes: Vec<EpisodeRow>,
    /// What to do when the playing stream fails or ends.
    pub(crate) watch: PlaybackWatch,
    /// The filters of the Sources menu (reset for every new video).
    pub(crate) source_filter: SourceFilter,
    /// How each source of the open list fared in its check.
    pub(crate) source_checks: Vec<SourceCheck>,
    /// The sources that failed in the player for the open video (kept across check results).
    pub(crate) player_failures: crate::player_failures::PlayerFailures,
    /// Token from `TitleCache::keep_only` so leave/close can save only this title.
    pub(crate) kept_sources: Option<title_cache::KeptTitle>,
    /// The saved repositories, in the database's order.
    pub(crate) repositories: Vec<core_model::RepositoryEntry>,
    /// The plugins the repositories offer, in the repositories' order.
    pub(crate) available: Vec<app_services::PluginHit>,
    /// Installed plugins' internal names mapped to `installed_at_ms` (0 when unknown).
    pub(crate) installed_times: std::collections::HashMap<String, i64>,
    /// How many listings the catalog left out because they are not video plugins.
    pub(crate) not_video_hidden: usize,
    /// The launch plugin-update check has run (it runs once per launch).
    pub(crate) plugin_check_started: bool,
    /// How many plugins the Plugins tab shows ("Show more" adds a page).
    pub(crate) plugin_page: usize,
    /// How many plugins the open repository detail view shows ("Show more" adds a page).
    pub(crate) repo_detail_page: usize,
    /// Where the remote's focus is on each screen.
    pub(crate) focus: std::collections::HashMap<FocusScreen, FocusGrid>,
    /// Background watcher collecting repositories added by aggregator plugins.
    pub(crate) repository_discovery: RepositoryDiscovery,
    /// Pending trust action awaiting confirmation in the SecurityDialog modal.
    pub(crate) pending_trust: Option<PendingTrustAction>,
    /// The WebView2 dialog and the runtime status behind it.
    pub(crate) webview: WebViewSession,
    /// The plugin settings dialog's fields and what the viewer typed.
    pub(crate) plugin_settings: PluginSettingsState,
    /// The live offscreen `Plugin.openSettings` surface state.
    pub(crate) settings_surface: PluginSettingsSurfaceState,
}

/// Which title the details page shows.
#[derive(Default, Clone)]
pub(crate) struct DetailsTarget {
    pub(crate) provider: String,
    pub(crate) url: String,
    pub(crate) data: String,
    pub(crate) media_key: String,
    pub(crate) poster_url: Option<String>,
    pub(crate) background_url: Option<String>,
    /// The episode (or movie) the viewer left off at.
    pub(crate) resume_media_key: Option<String>,
    /// The title's ids in the skip-time databases, and the provider's kind of title.
    pub(crate) skip_ids: skip_times::ExternalIds,
    pub(crate) media_type: String,
    /// When true, episodes are listed newest-first instead of oldest-first.
    pub(crate) episodes_descending: bool,
    /// Active 20-episode chunk index within the selected season.
    pub(crate) episode_chunk: usize,
    /// Ephemeral artwork URLs hydrated for this title page (forgotten on close).
    pub(crate) ephemeral_urls: Vec<String>,
    /// The language group shown (`None` for a title without episodes).
    pub(crate) dub: Option<core_model::DubStatus>,
    /// The provider's extras of the page (season names, logo, trailers…).
    pub(crate) extras: crate::ui_events::TitleExtras,
    /// The streams of the page's trailers, once found (`trailer_playback`).
    pub(crate) trailer_streams: Vec<core_model::PlayableLink>,
}

impl Session {
    /// Stops an in-flight open and drops its late answers (and skip lookups / key seeks).
    /// Used when leaving or closing the player so `OpenReady` cannot reopen it.
    pub(crate) fn abandon_open(&mut self) {
        self.control.cancel_open();
        if let Some(delivery) = self.subtitle_delivery.take() {
            delivery.stop();
        }
        self.sources_loading = false;
        self.sources_searching = false;
        self.sources_refreshing = false;
        self.load_focus = LoadFocus::Auto;
        self.tickets.cancel(RequestKind::Open);
        self.open_ticket = None;
        self.tickets.cancel(RequestKind::Skips);
        self.seeks.cancel();
        self.clicks = ClickSorter::default();
    }

    /// Clears per-stream UI state when a different video starts opening.
    pub(crate) fn reset_for_new_open(&mut self) {
        self.start_over = None;
        if let Some(delivery) = self.subtitle_delivery.take() {
            delivery.stop();
        }
        self.ready_subtitles.clear();
        self.delivered_subtitle_urls.clear();
        self.provider_subtitles.clear();
        self.sources_loading = true;
        self.sources_searching = true;
        self.sources_refreshing = false;
        self.load_focus = LoadFocus::Auto;
        self.tickets.cancel(RequestKind::Skips);
        self.seeks.cancel();
        self.timeline = Timeline::default();
        self.source_checks.clear();
        self.player_failures.clear();
        self.shown_tracks.clear();
    }

    /// The open video's sources as the viewer sees them: the checks' list with every source that
    /// failed in the player marked broken.
    pub(crate) fn sources_seen(&self) -> playback_session::CheckedOpen {
        self.player_failures.apply(self.live.snapshot())
    }

    /// Whether source `index` of the open video can skip ahead; an unchecked one counts as
    /// seekable, as the player treated every source before the check knew.
    pub(crate) fn seek_of(&self, index: usize) -> SeekSupport {
        self.sources_seen()
            .links
            .get(index)
            .and_then(|(_, health)| health.as_ref())
            .and_then(LinkHealth::seek)
            .unwrap_or_default()
    }

    /// Stops the in-flight open/refresh and starts a new one under a fresh ticket and control.
    pub(crate) fn begin_source_refresh(&mut self) -> (OpenControl, crate::request_tickets::Ticket) {
        self.control.cancel_open();
        if let Some(delivery) = self.subtitle_delivery.take() {
            delivery.stop();
        }
        self.control = OpenControl::default();
        self.sources_loading = true;
        self.sources_searching = true;
        self.sources_refreshing = true;
        self.load_focus = LoadFocus::Auto;
        let ticket = self.tickets.issue(RequestKind::Open);
        self.open_ticket = Some(ticket);
        (self.control.clone(), ticket)
    }

    /// True when the active subtitle downloader reports preferred languages are satisfied, or
    /// when nothing is downloaded (stream checks must never wait for subtitles that cannot come).
    pub(crate) fn is_preferred_subtitles_satisfied(&self) -> bool {
        self.subtitle_delivery
            .as_ref()
            .is_none_or(SubtitleDeliveryHandle::is_preferred_satisfied)
    }

    /// Applies `focus` to stream checking and subtitle downloading for the current open.
    pub(crate) fn apply_load_focus(&mut self, focus: LoadFocus, player_open: bool) {
        self.load_focus = focus;
        match focus {
            LoadFocus::Sources => {
                self.control.resume_checks_now();
                if let Some(delivery) = &self.subtitle_delivery {
                    delivery.set_paused(true);
                }
            }
            LoadFocus::Subtitles => {
                if let Some(delivery) = &self.subtitle_delivery {
                    delivery.set_paused(false);
                }
                self.control.pin_subtitles_focus();
            }
            LoadFocus::Auto => {
                let satisfied = self.is_preferred_subtitles_satisfied();
                if let Some(delivery) = &self.subtitle_delivery {
                    delivery.set_paused(false);
                }
                self.control.resume_checks_now();
                if player_open && self.sources_searching && !satisfied {
                    self.control.prioritize_subtitles();
                }
            }
        }
    }

    /// Pauses background stream checks automatically once playback starts if subtitles still load.
    pub(crate) fn on_stream_ready_focus(&self) {
        if self.sources_searching
            && self.load_focus == LoadFocus::Auto
            && !self.is_preferred_subtitles_satisfied()
        {
            self.control.prioritize_subtitles();
        }
    }

    /// Resumes automatic stream checks once preferred subtitles are ready.
    pub(crate) fn on_subtitle_ready_focus(&self) {
        if self.load_focus == LoadFocus::Auto && self.is_preferred_subtitles_satisfied() {
            self.control.signal_subtitles_satisfied();
        }
    }

    /// Releases manual Subtitles focus and resumes stream checks when playback needs a fallback.
    pub(crate) fn on_playback_failed_focus(&mut self) -> LoadFocus {
        let next = self.load_focus.on_playback_failed();
        self.load_focus = next;
        self.control.resume_checks_now();
        if next != LoadFocus::Sources {
            if let Some(delivery) = &self.subtitle_delivery {
                delivery.set_paused(false);
            }
        }
        next
    }

    /// Releases manual Subtitles focus when subtitle loading completes.
    pub(crate) fn on_subtitles_finished_focus(&mut self) -> bool {
        if self.load_focus == LoadFocus::Subtitles {
            self.load_focus = LoadFocus::Auto;
            self.control.resume_checks_now();
            true
        } else {
            false
        }
    }

    /// Clears loading flags, resets focus to Auto, and closes subtitle discovery on open finish.
    pub(crate) fn on_open_finished_cleanup(&mut self) {
        self.sources_loading = false;
        self.sources_searching = false;
        self.sources_refreshing = false;
        self.load_focus = LoadFocus::Auto;
        if let Some(delivery) = &self.subtitle_delivery {
            delivery.set_paused(false);
            delivery.finish_discovery();
        }
    }
}

/// Keeps the playing stream selected by URL after `links` is replaced during open or refresh.
pub(crate) fn resolve_selected_index(
    links: &[core_model::PlayableLink],
    playing_url: Option<&str>,
    fallback: Option<usize>,
) -> usize {
    if let Some(url) = playing_url {
        if let Some(index) = links.iter().position(|link| link.url == url) {
            return index;
        }
    }
    fallback.filter(|index| *index < links.len()).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn abandon_open_cancels_open_skips_and_waiting_seeks() {
        let mut session = Session::default();
        let open = session.tickets.issue(RequestKind::Open);
        let skips = session.tickets.issue(RequestKind::Skips);
        let _ = session.seeks.press(1_000, std::time::Instant::now());
        let _ = session.seeks.press(2_000, std::time::Instant::now());
        assert!(session.seeks.pending().is_some());
        session.abandon_open();
        assert!(!session.tickets.is_current(open));
        assert!(!session.tickets.is_current(skips));
        assert!(session.seeks.pending().is_none());
        assert!(session
            .control
            .cancel
            .load(std::sync::atomic::Ordering::SeqCst));
    }

    #[test]
    fn reset_for_new_open_clears_timeline_skips_seeks_and_checks() {
        let mut session = Session::default();
        let skips = session.tickets.issue(RequestKind::Skips);
        session.timeline.read_for = Some(1_400_000);
        session.source_checks = vec![crate::playback_watch::SourceCheck::Working];
        let _ = session.seeks.press(1_000, std::time::Instant::now());
        let _ = session.seeks.press(2_000, std::time::Instant::now());
        session.reset_for_new_open();
        assert!(!session.tickets.is_current(skips));
        assert_eq!(session.timeline.read_for, None);
        assert!(session.source_checks.is_empty());
        assert!(session.seeks.pending().is_none());
    }

    #[test]
    fn begin_source_refresh_cancels_prior_control_and_issues_new_ticket() {
        use std::sync::atomic::Ordering;
        let mut session = Session::default();
        let prior_control = session.control.clone();
        let prior = session.tickets.issue(RequestKind::Open);
        let (control, ticket) = session.begin_source_refresh();
        assert!(prior_control.cancel.load(Ordering::SeqCst));
        assert!(!session.tickets.is_current(prior));
        assert!(session.tickets.is_current(ticket));
        assert!(!control.cancel.load(Ordering::SeqCst));
    }

    #[test]
    fn focus_transitions_drive_auto_and_manual_modes() {
        use playback_session::CheckPriority;

        let dir = std::env::temp_dir().join(format!("cs_session_modes_{}", std::process::id()));
        let mut session = Session::default();
        session.reset_for_new_open();
        attach_instant_delivery(&mut session, &dir);
        assert_eq!(
            (session.load_focus, session.control.check_priority()),
            (LoadFocus::Auto, CheckPriority::Normal)
        );

        session.on_stream_ready_focus();
        assert!(matches!(
            session.control.check_priority(),
            CheckPriority::SubtitlesAuto { .. }
        ));

        session.apply_load_focus(LoadFocus::Sources, true);
        assert_eq!(
            (session.load_focus, session.control.check_priority()),
            (LoadFocus::Sources, CheckPriority::Normal)
        );

        session.apply_load_focus(LoadFocus::Subtitles, true);
        assert_eq!(
            (session.load_focus, session.control.check_priority()),
            (LoadFocus::Subtitles, CheckPriority::SubtitlesPinned)
        );

        session.apply_load_focus(LoadFocus::Auto, true);
        assert!(matches!(
            session.control.check_priority(),
            CheckPriority::SubtitlesAuto { .. }
        ));

        session.apply_load_focus(LoadFocus::Auto, false);
        assert_eq!(session.control.check_priority(), CheckPriority::Normal);
    }

    #[test]
    fn focus_transitions_handle_fallback_and_subtitles_finished() {
        use playback_session::CheckPriority;

        let mut session = Session::default();
        session.reset_for_new_open();

        session.apply_load_focus(LoadFocus::Subtitles, true);
        assert_eq!(
            (
                session.on_playback_failed_focus(),
                session.control.check_priority()
            ),
            (LoadFocus::Auto, CheckPriority::Normal)
        );

        session.apply_load_focus(LoadFocus::Sources, true);
        assert_eq!(session.on_playback_failed_focus(), LoadFocus::Sources);
        assert!(!session.on_subtitles_finished_focus());

        session.apply_load_focus(LoadFocus::Subtitles, true);
        assert!(session.on_subtitles_finished_focus());
        assert_eq!(
            (session.load_focus, session.control.check_priority()),
            (LoadFocus::Auto, CheckPriority::Normal)
        );
    }

    #[test]
    fn open_finished_cleanup_resets_loading_flags_and_focus() {
        let mut session = Session::default();
        session.reset_for_new_open();
        session.apply_load_focus(LoadFocus::Sources, true);
        session.on_open_finished_cleanup();
        assert_eq!(
            (
                session.sources_loading,
                session.sources_searching,
                session.load_focus
            ),
            (false, false, LoadFocus::Auto)
        );
    }

    fn attach_instant_delivery(session: &mut Session, dir: &std::path::Path) {
        use std::collections::HashSet;
        use std::sync::Arc;
        use std::time::Duration;
        use subtitle_store::{
            FetchError, LoadOptions, SubtitleCache, SubtitleFetcher, SubtitleLoader,
        };

        struct InstantSub;
        impl SubtitleFetcher for InstantSub {
            fn fetch(&self, url: &str, _: &[(String, String)]) -> Result<Vec<u8>, FetchError> {
                Ok(format!("WEBVTT\n\n00:00.000 --> 00:05.000\n{url}\n").into_bytes())
            }
        }

        let cache = Arc::new(SubtitleCache::new(
            dir.to_path_buf(),
            Duration::from_secs(60),
        ));
        let loader = Arc::new(SubtitleLoader::new(
            cache,
            Arc::new(InstantSub),
            LoadOptions {
                attempts: 1,
                backoff: Duration::from_millis(1),
            },
        ));
        let pump = crate::background_work::EventPump::new();
        let ticket = session.tickets.issue(RequestKind::Open);
        let delivery =
            SubtitleDeliveryHandle::start(super::super::subtitle_delivery::DeliveryRequest {
                loader,
                title_key: "p\nt".into(),
                preferred: vec![player_api::ENGLISH],
                already_delivered: HashSet::new(),
                ticket,
                sender: pump.sender(),
            });
        session.subtitle_delivery = Some(delivery);
    }

    #[test]
    fn without_subtitle_downloads_stream_ready_keeps_checking_sources() {
        use playback_session::CheckPriority;

        let mut session = Session::default();
        session.reset_for_new_open();
        assert!(session.subtitle_delivery.is_none());
        assert!(session.is_preferred_subtitles_satisfied());
        session.on_stream_ready_focus();
        assert_eq!(session.control.check_priority(), CheckPriority::Normal);
        session.apply_load_focus(LoadFocus::Auto, true);
        assert_eq!(session.control.check_priority(), CheckPriority::Normal);
    }

    #[test]
    fn open_ticket_follows_refresh_and_is_cleared_on_close() {
        let mut session = Session::default();
        let (_, ticket) = session.begin_source_refresh();
        assert_eq!(session.open_ticket, Some(ticket));
        session.abandon_open();
        assert_eq!(session.open_ticket, None);
    }

    #[test]
    fn subtitle_ready_focus_signals_open_control_when_preferred_satisfied() {
        use playback_session::CheckPriority;
        use std::time::Duration;

        let dir = std::env::temp_dir().join(format!("cs_session_focus_{}", std::process::id()));
        let mut session = Session::default();
        session.reset_for_new_open();
        attach_instant_delivery(&mut session, &dir);

        session.on_stream_ready_focus();
        assert!(matches!(
            session.control.check_priority(),
            CheckPriority::SubtitlesAuto { .. }
        ));
        session.apply_load_focus(LoadFocus::Sources, true);
        session.apply_load_focus(LoadFocus::Subtitles, true);
        session.on_playback_failed_focus();
        session.apply_load_focus(LoadFocus::Auto, true);
        if let Some(d) = &session.subtitle_delivery {
            d.submit(&[
                core_model::SubtitleTrack {
                    lang: "English".into(),
                    url: "https://s.test/1.vtt".into(),
                    headers: None,
                },
                core_model::SubtitleTrack {
                    lang: "English".into(),
                    url: "https://s.test/2.vtt".into(),
                    headers: None,
                },
            ]);
            let deadline = std::time::Instant::now() + Duration::from_secs(5);
            while !d.is_preferred_satisfied() && std::time::Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(5));
            }
        }
        session.on_subtitle_ready_focus();
        assert_eq!(session.control.check_priority(), CheckPriority::Normal);
        session.on_open_finished_cleanup();
        session.abandon_open();
        let _ = std::fs::remove_dir_all(dir);
    }
}
