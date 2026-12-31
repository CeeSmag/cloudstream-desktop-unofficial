//! Results of background work, handed to the Slint event loop.

use crate::bridge::{
    ChannelToOpen, ExtensionsCatalog, HomeContent, HomePreviewBatch, PreloadedMainTab,
    SearchSummary, WatchedState,
};
use crate::request_tickets::Ticket;

/// One finished piece of background work for the UI thread to show.
#[derive(Debug)]
pub(crate) enum UiEvent {
    StartupProgress {
        finished: usize,
        total: usize,
        current: String,
    },
    StartupDone {
        error: Option<String>,
    },
    /// Home's provider is known from the last run: Home can load before the other plugins do.
    /// Carries the Home saved in the last session, if any.
    HomePluginKnown(
        Box<app_services::KnownPlugins>,
        Option<Box<crate::bridge::HomePageSnapshot>>,
    ),
    /// The plugins left out by `HomePluginKnown` have loaded beside Home.
    PendingPluginsLoaded {
        error: Option<String>,
    },
    HomeLoaded(Ticket, HomeContent),
    /// The next rows of a Home that is still loading, in the provider's order.
    HomeRowsArrived(Ticket, HomeContent),
    HomePreviewLoaded(Ticket, HomePreviewBatch),
    /// Answers for the live guide and for watching a channel.
    Live(Ticket, LiveEvent),
    HomeSectionPageLoaded(Ticket, HomeSectionPage),
    SearchLoaded(Ticket, SearchSummary),
    BrowseLoaded(Ticket, Result<app_services::BrowsePage, String>),
    BrowseMatched(Ticket, BrowseMatch),
    DetailsLoaded(Ticket, Box<DetailsPage>),
    DetailsFailed(Ticket, String),
    OpenProgress(Ticket, playback_session::OpenProgress),
    OpenReady(Ticket, usize),
    OpenUpdate(Ticket, playback_session::CheckedOpen),
    OpenFinished(Ticket),
    OpenFailed(Ticket, String),
    /// A downloaded, normalized local subtitle file ready for the player.
    SubtitleReady(Ticket, ReadySubtitleEvent),
    /// The subtitle file at this address, found online, could not be made ready.
    OnlineSubtitleFailed(Ticket, String),
    /// What the search for online subtitles in one language came to.
    OnlineSubtitlesFound(Ticket, Box<crate::bridge::OnlineAnswer>),
    /// What the video's sources said after its stream broke off.
    SourcesAsked(Ticket, playback_session::SourcesAnswer),
    /// Online skip times for the stream the ticket was issued for.
    SkipTimesFound(Ticket, Vec<crate::skip_segments::Segment>),
    Notice(String),
    UpdateState(UpdateViewState),
    UpdateDownloadProgress {
        label: String,
        percent: u8,
    },
    /// The data folder was measured (Settings > Storage).
    StorageMeasured(app_services::StorageUsage),
    /// A plugin or repository change finished; the message says how.
    ExtensionChanged {
        message: String,
        watch_repositories: bool,
        /// Per-file inline fallback notes to set (`Some`) or clear (`None`) on the UI thread.
        update_notes: Vec<(String, Option<String>)>,
    },
    /// A plugin was refused for security reasons; open the structured security warning modal.
    ExtensionSecurityBlocked {
        hit: Option<Box<app_services::PluginHit>>,
        block: Box<app_services::SecurityBlock>,
    },
    /// The repositories and the plugins they offer were read.
    ExtensionsLoaded(Ticket, Box<ExtensionsCatalog>),
    /// Repositories discovered asynchronously by an aggregator plugin.
    RepositoriesDiscovered {
        added: usize,
        repositories: Vec<core_model::RepositoryEntry>,
    },
    /// Discovered repositories have settled; reload the full plugin catalog once.
    ReloadExtensionsCatalog,
    /// The WebView2 runtime status changed, or its install moved on.
    WebView(crate::bridge::WebViewEvent),
    /// A plugin's settings were read for the settings dialog.
    PluginSettingsListed(Ticket, Result<crate::bridge::ListedSettings, String>),
    /// A save from the settings dialog finished; the message says how.
    PluginSettingsSaved(Ticket, Result<String, String>),
    /// Something new from the open settings screen of a plugin, or why it failed.
    PluginSettingsUiUpdated(Ticket, Box<crate::settings_ui_worker::Answer>),
    /// What happened in the web pages of a plugin's settings.
    PluginPagesMoved(Ticket, Vec<core_model::PageEvent>),
    /// The streams of the open title page's trailers (empty when none plays).
    TrailersFound(Ticket, Vec<core_model::PlayableLink>),
    /// What was watched of the open title page's title, read again after the player.
    WatchedStateRead(Ticket, Box<WatchedState>),
    /// Background data-only warm-up of Layer 2 (`N-1`) after returning from Layer 4 to Layer 3.
    PagePreloaded(Ticket, Box<PreloadedMainTab>),
    /// The lines of the subtitle that shows (empty when it has none the app can read).
    SubtitleLinesRead(Ticket, Vec<subtitle_store::SubtitleLine>),
}

impl UiEvent {
    /// The request this answers, for answers that a newer request can make stale.
    pub(crate) fn ticket(&self) -> Option<Ticket> {
        match self {
            Self::HomeLoaded(ticket, _)
            | Self::HomeRowsArrived(ticket, _)
            | Self::HomePreviewLoaded(ticket, _)
            | Self::HomeSectionPageLoaded(ticket, _)
            | Self::SearchLoaded(ticket, _)
            | Self::BrowseLoaded(ticket, _)
            | Self::BrowseMatched(ticket, _)
            | Self::DetailsLoaded(ticket, _)
            | Self::DetailsFailed(ticket, _)
            | Self::OpenProgress(ticket, _)
            | Self::OpenReady(ticket, _)
            | Self::OpenUpdate(ticket, _)
            | Self::OpenFinished(ticket)
            | Self::OpenFailed(ticket, _)
            | Self::SubtitleReady(ticket, _)
            | Self::OnlineSubtitleFailed(ticket, _)
            | Self::OnlineSubtitlesFound(ticket, _)
            | Self::SourcesAsked(ticket, _)
            | Self::SkipTimesFound(ticket, _)
            | Self::PluginSettingsListed(ticket, _)
            | Self::PluginSettingsSaved(ticket, _)
            | Self::PluginSettingsUiUpdated(ticket, _)
            | Self::PluginPagesMoved(ticket, _)
            | Self::TrailersFound(ticket, _)
            | Self::WatchedStateRead(ticket, _)
            | Self::PagePreloaded(ticket, _)
            | Self::SubtitleLinesRead(ticket, _)
            | Self::ExtensionsLoaded(ticket, _)
            | Self::Live(ticket, _) => Some(*ticket),
            _ => None,
        }
    }
}

/// What the live guide and channel watching hear back from the workers.
#[derive(Debug)]
pub(crate) enum LiveEvent {
    /// The chosen channel's description from the plugin, or why it could not be read.
    Description(Result<String, String>),
    /// A channel's stream data, ready to open.
    ReadyToOpen(Box<ChannelToOpen>),
    /// The channel could not be opened; the text says why.
    OpenFailed(String),
}

/// A loaded title page.
#[derive(Debug, Clone)]
pub(crate) struct DetailsPage {
    pub title: String,
    pub plot: String,
    pub resume: String,
    /// The episode (or movie) the viewer left off at (resolved to the current episode's `data`).
    pub resume_media_key: Option<String>,
    /// Structural resume target (`media_key`, `season`, `episode`) so resume survives `data` changes.
    pub resume_target: Option<crate::episode_identity::ResumeTarget>,
    /// Every episode of every language group, in the provider's order.
    pub episodes: Vec<EpisodeRow>,
    /// The language group the page opens on (`None` without episodes).
    pub dub: Option<core_model::DubStatus>,
    pub poster_url: Option<String>,
    pub background_url: Option<String>,
    pub provider: String,
    pub url: String,
    pub data: String,
    pub media_key: String,
    /// The title's ids in the skip-time databases, and the provider's kind of title.
    pub skip_ids: skip_times::ExternalIds,
    pub media_type: String,
    pub year: Option<i32>,
    /// CloudStream rating scale (out of 10,000).
    pub rating: Option<i32>,
    pub duration_minutes: Option<i32>,
    /// The provider's genres and tags.
    pub tags: Vec<String>,
    /// Cast members in the provider's order (with optional portraits and roles).
    pub cast_members: Vec<core_model::CastMember>,
    /// The provider's extras: status, next airing, season names, logo, trailers…
    pub extras: TitleExtras,
}

/// What a title page shows beyond its episodes, as the provider sent it.
#[derive(Debug, Clone, Default)]
pub(crate) struct TitleExtras {
    pub show_status: Option<core_model::ShowStatus>,
    /// Age rating label ("PG-13").
    pub content_rating: Option<String>,
    pub next_airing: Option<core_model::NextAiring>,
    /// Announced, not playable yet: the page shows "Coming soon…" instead of Play and episodes.
    pub coming_soon: bool,
    pub season_names: Vec<core_model::SeasonName>,
    /// Shown instead of the title text once it loads.
    pub logo_url: Option<String>,
    /// The provider's headers for the poster, background and logo downloads.
    pub poster_headers: Vec<(String, String)>,
    /// Titles of the same provider recommended with this one.
    pub recommendations: Vec<core_model::SearchResult>,
    /// The title's trailers, in the provider's order.
    pub trailers: Vec<core_model::Trailer>,
    /// Running time in minutes, to tell the film from other videos.
    pub run_time_minutes: Option<i32>,
}

/// One episode line of a title page.
#[derive(Debug, Clone, Default)]
pub(crate) struct EpisodeRow {
    pub name: String,
    pub code: String,
    /// `"Episode 1"` (or `"Episode"` when unnumbered).
    pub episode_label: String,
    pub data: String,
    /// Seen to 80 % or more.
    pub watched: bool,
    /// How far it was watched, 0 to 1 (0 when never started).
    pub progress: f32,
    /// The provider's summary of the episode.
    pub description: String,
    /// Season number, -1 when unknown.
    pub season: i32,
    /// Episode number, if known.
    pub episode: Option<i32>,
    /// Optional episode still / thumbnail address.
    pub poster_url: Option<String>,
    /// The language group the provider listed it in.
    pub dub: core_model::DubStatus,
    /// Air date, milliseconds since the Unix epoch (UTC).
    pub date_ms: Option<i64>,
    /// The episode's own rating.
    pub score: Option<core_model::Score>,
    /// Running time in minutes.
    pub run_time_minutes: Option<i32>,
}

/// The provider's entry found for a Browse title, if any.
#[derive(Debug, Clone)]
pub(crate) struct BrowseMatch {
    pub title: String,
    pub found: Option<core_model::SearchResult>,
}

/// One loaded page of an expanded Home shelf.
#[derive(Debug, Clone)]
pub(crate) struct HomeSectionPage {
    pub(crate) shelf_index: usize,
    pub(crate) page: u32,
    pub(crate) result: Result<(Vec<core_model::SearchResult>, bool), String>,
}

/// A normalized local subtitle ready to hand to the player, paired with its original remote URL.
#[derive(Debug, Clone)]
pub(crate) struct ReadySubtitleEvent {
    pub(crate) remote_url: String,
    pub(crate) track: core_model::SubtitleTrack,
}

/// Which poster model an artwork result belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum PosterKind {
    Search,
    Browse,
    Library,
    Continue,
    Shelf,
    HomeExpanded,
    /// The channel list of the live guide.
    Channel,
}

/// Which plugin or repository list an icon belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum IconList {
    /// Settings > Repositories.
    Repositories,
    /// The plugins to install in Settings > Plugins.
    Catalog,
    /// The installed plugins.
    Installed,
    /// One repository's plugins and its header.
    RepositoryDetail,
}

/// Snapshot of the Settings > App updates card and top-bar update pill.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct UpdateViewState {
    pub(crate) label: String,
    pub(crate) badge: String,
    pub(crate) version: String,
    pub(crate) notes: String,
    pub(crate) can_apply: bool,
    pub(crate) busy: bool,
    pub(crate) downloading: bool,
    pub(crate) progress_percent: u8,
}
