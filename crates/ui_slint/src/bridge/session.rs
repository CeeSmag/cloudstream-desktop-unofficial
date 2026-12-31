//! State the UI thread keeps between callbacks.

use std::sync::atomic::AtomicBool;
use std::sync::Arc;

use app_services::{LinkHealth, PlaybackItem, SeekSupport};
use playback_session::{LiveSources, LoadFocus, OpenControl};

use crate::browse_filters::BrowseFilters;
use crate::click_sorter::ClickSorter;
use crate::cursor_policy::CursorPolicy;
use crate::focus_grid::FocusGrid;
use crate::keep_awake_policy::KeepAwakePolicy;
use crate::playback_watch::{PlaybackWatch, SourceCheck};
use crate::repository_discovery::RepositoryDiscovery;
use crate::seek_scheduler::SeekScheduler;
use crate::source_menu::SourceFilter;

use super::details_lifecycle::ClearedDetailsCounts;
use super::focus_screens::FocusScreen;
use super::home_expanded::ExpandedShelfState;
use super::home_loading::HomeShelf;
use super::home_preview::HomePreviewState;
use super::home_refresh::UnfinishedHome;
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
    /// The card site checks are shown on.
    pub(crate) check_card: super::check_card::CheckCardSession,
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
    /// The subtitle's lines while the viewer chooses the one they hear.
    pub(crate) line_match: Option<super::subtitle_line_match::LineMatch>,
    /// Subtitles looked for and found online.
    pub(crate) online: super::online_subtitle_search::OnlineSearch,
    pub(crate) target: Option<PlaybackItem>,
    pub(crate) episode_data: String,
    pub(crate) details: DetailsTarget,
    pub(crate) last_frame: u64,
    /// How often the interface stood still while the player was open (for the log).
    pub(crate) interface_pauses: crate::interface_pauses::InterfacePauses,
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
    /// Whether the OS display/system wake lock is currently held for active video playback.
    pub(crate) keep_awake: KeepAwakePolicy,
    /// The size the player renders at (physical pixels).
    pub(crate) surface_size: (u32, u32),
    pub(crate) tickets: RequestTickets,
    /// The Home shelves of the active provider, with their paging metadata.
    pub(crate) home_shelves: Vec<HomeShelf>,
    /// Which Home arrivals of this launch were logged.
    pub(crate) home_timing: crate::home_timing::HomeTiming,
    /// Set while the Home on screen is not the provider's full answer yet (`home_refresh`).
    pub(crate) unfinished_home: Option<UnfinishedHome>,
    /// Stops the Home load under way from asking for more rows once another one replaces it.
    pub(crate) home_stop: Arc<AtomicBool>,
    /// When the launch stops waiting for a slow Home; none once it stopped (`plugin_startup`).
    pub(crate) home_deadline: Option<std::time::Instant>,
    /// Plugins still to load once Home has arrived (`plugin_startup`).
    pub(crate) pending_plugins: Option<app_services::KnownPlugins>,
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
    /// How long the opened film or episode should be.
    pub(crate) expected_length: app_services::ExpectedLength,
    /// What the player found wrong with the source that plays.
    pub(crate) flaws: crate::flaw_watch::FlawWatch,
    /// A video was opened and its stream has not started: the player still speaks of the one
    /// before, whose end says nothing about this one.
    pub(crate) is_opening: bool,
    /// The interruption of the stream that plays, while its connection is lost.
    pub(crate) interruption: crate::interruption::Interruption,
    /// Held while the video's sources are being asked whether they answer again; letting go of it
    /// stops the asking.
    pub(crate) asking_sources: Option<Arc<()>>,
    /// The saved repositories, in the database's order.
    pub(crate) repositories: Vec<core_model::RepositoryEntry>,
    /// The plugins the repositories offer, in the repositories' order.
    pub(crate) available: Vec<app_services::PluginHit>,
    /// The installed plugins and their tiles, before the page's search.
    pub(crate) installed: super::plugin_list::InstalledPlugins,
    /// Installed plugins' internal names mapped to `installed_at_ms` (0 when unknown).
    pub(crate) installed_times: std::collections::HashMap<String, i64>,
    /// Per-plugin inline fallback notes after a failed update (`file_name` -> message).
    pub(crate) plugin_update_notes: std::collections::HashMap<String, String>,
    /// How many listings the catalog left out because they are not video plugins.
    pub(crate) not_video_hidden: usize,
    /// The launch plugin-update check has run (it runs once per launch).
    pub(crate) plugin_check_started: bool,
    /// How many plugins to install the Plugins page shows ("Show more" adds a page).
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
    /// Generation guard coordinating immediate GL detach and background `libmpv` release on exit.
    pub(crate) player_release: crate::player_release_guard::PlayerReleaseGuard,
    /// Counts down 20 s after playback settles before parking idle plugin JVMs.
    pub(crate) playback_plugin_parker: crate::playback_plugin_parker::PlaybackPluginParker,
    /// Counts down 5 s after entering Layer 4 playback before parking the Cloudflare helper.
    pub(crate) playback_helper_parker: crate::playback_plugin_parker::PlaybackPluginParker,
    /// Scroll viewports and active hydration windows across every scrollable screen.
    pub(crate) viewports: super::viewport_hydration::ViewportState,
    /// The loading scope of each picture surface (`surface_reconcile`).
    pub(crate) surface_scopes: super::surface_reconcile::SurfaceScopes,
    /// Which Layer 2 Main-page (if any) currently holds RAM (`Suspended`, `DataOnly`, or `Full`).
    pub(crate) layer2_residency: crate::layer_stack::Layer2Residency,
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
    /// The episode (or movie) the viewer left off at (resolved to the current episode's `data`).
    pub(crate) resume_media_key: Option<String>,
    /// Structural resume target (`media_key`, `season`, `episode`) so resume survives `data` changes.
    pub(crate) resume_target: Option<crate::episode_identity::ResumeTarget>,
    /// The title's ids in the skip-time databases, and the provider's kind of title.
    pub(crate) skip_ids: skip_times::ExternalIds,
    pub(crate) media_type: String,
    /// The year it came out.
    pub(crate) year: Option<i32>,
    /// When true, episodes are listed newest-first instead of oldest-first.
    pub(crate) episodes_descending: bool,
    /// Active 20-episode chunk index within the selected season.
    pub(crate) episode_chunk: usize,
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
        self.is_opening = false;
        self.tickets.cancel(RequestKind::Skips);
        self.forget_online_subtitles();
        self.forget_interruption();
        self.seeks.cancel();
        self.clicks = ClickSorter::default();
    }

    /// Drops all per-title Details vectors, extras, and metadata immediately so nothing from a
    /// closed or replaced Details page lingers in RAM.
    pub(crate) fn clear_details_state(&mut self) -> ClearedDetailsCounts {
        let counts = ClearedDetailsCounts {
            episodes: self.episodes.len(),
            all_episodes: self.all_episodes.len(),
            recommendations: self.details.extras.recommendations.len(),
        };
        self.details = DetailsTarget::default();
        self.online.forget_title();
        self.episodes = Vec::new();
        self.all_episodes = Vec::new();
        self.viewports.details.go_to_start();
        counts
    }

    /// Drops all per-video playback vectors, caches, and track state immediately when exiting the
    /// player so nothing from the closed stream lingers in RAM.
    pub(crate) fn clear_playback_state(&mut self) {
        self.check_card.reset_for_video();
        self.links.clear();
        self.links.shrink_to_fit();
        self.live = LiveSources::new();
        self.ready_subtitles.clear();
        self.ready_subtitles.shrink_to_fit();
        self.delivered_subtitle_urls.clear();
        self.delivered_subtitle_urls.shrink_to_fit();
        self.provider_subtitles.clear();
        self.provider_subtitles.shrink_to_fit();
        self.source_checks.clear();
        self.source_checks.shrink_to_fit();
        self.player_failures.clear();
        self.expected_length = app_services::ExpectedLength::Any;
        self.flaws = crate::flaw_watch::FlawWatch::default();
        self.shown_tracks.clear();
        self.shown_tracks.shrink_to_fit();
        self.timeline = Timeline::default();
        self.selected = 0;
        self.start_over = None;
        self.forget_line_match();
        self.forget_online_subtitles();
        self.target = None;
        self.episode_data.clear();
        self.episode_data.shrink_to_fit();
        self.watch.reset();
        self.last_frame = 0;
    }

    /// Another stream starts, or none: whatever the last one was waiting for is over.
    pub(crate) fn forget_interruption(&mut self) {
        self.interruption = crate::interruption::Interruption::default();
        self.asking_sources = None;
    }

    /// Puts the subtitle's lines away, with the answer of a file still being read.
    pub(crate) fn forget_line_match(&mut self) -> Option<super::subtitle_line_match::LineMatch> {
        self.tickets.cancel(RequestKind::SubtitleLines);
        self.line_match.take()
    }

    /// Clears per-stream UI state when a different video starts opening.
    pub(crate) fn reset_for_new_open(&mut self) {
        self.check_card.reset_for_video();
        self.is_opening = true;
        self.start_over = None;
        self.forget_line_match();
        self.forget_online_subtitles();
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
        self.forget_interruption();
        self.seeks.cancel();
        self.timeline = Timeline::default();
        self.source_checks.clear();
        self.player_failures.clear();
        self.flaws = crate::flaw_watch::FlawWatch::default();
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

    /// What decodes source `index` of the open video on this PC, as far as its check knew.
    pub(crate) fn decoding_of(&self, index: usize) -> app_services::Decoding {
        self.sources_seen()
            .links
            .get(index)
            .and_then(|(_, health)| health.as_ref())
            .and_then(LinkHealth::decoding)
            .unwrap_or_default()
    }

    /// Why source `index` of the open video is a bad choice, as far as is known.
    pub(crate) fn flaw_of(&self, index: usize) -> Option<app_services::SourceFlaw> {
        let seen = self.sources_seen();
        seen.links
            .get(index)
            .and_then(|(_, health)| health.as_ref())
            .and_then(LinkHealth::flaw)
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
#[path = "session_tests.rs"]
mod tests;
