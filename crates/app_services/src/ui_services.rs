//! Bundle of application services handed to any UI shell.

use std::sync::Arc;

use online_subtitles::OnlineSubtitles;
use page_cache::PageCache;
use poster_artwork::ArtworkLoader;
use subtitle_store::{SubtitleCache, SubtitleLoader};
use title_cache::TitleCache;

use crate::{
    CatalogService, Clock, ExtensionService, LibraryService, PlaybackService, RepositoryService,
    SettingsService, StreamResolver, TrailerService,
};

/// Everything the UI may ask for. Built once in `app_shell`.
#[derive(Clone)]
pub struct UiServices {
    /// Repositories the user subscribed to.
    pub repositories: RepositoryService,
    /// Extension install/load.
    pub extensions: ExtensionService,
    /// Search, home page and details.
    pub catalog: CatalogService,
    /// Title/episode to stream resolution.
    pub streams: Arc<StreamResolver>,
    /// A title's trailer to streams.
    pub trailers: TrailerService,
    /// Playback, or `None` when the player could not be started.
    pub playback: Option<Arc<PlaybackService>>,
    /// Why playback is unavailable, shown in Settings.
    pub player_problem: Option<String>,
    /// Saved titles and history.
    pub library: LibraryService,
    /// Typed settings.
    pub settings: SettingsService,
    /// Time source for timestamps the UI records.
    pub clock: Arc<dyn Clock>,
    /// On-disk stream source cache for fast reopen.
    pub title_cache: Arc<TitleCache>,
    /// On-disk subtitle files; only the open title keeps entries after a switch.
    pub subtitles: Arc<SubtitleCache>,
    /// Downloads, normalizes, and caches external subtitle files into [`Self::subtitles`].
    pub subtitle_loader: Arc<SubtitleLoader>,
    /// Poster and artwork images, downloaded and decoded off the UI thread.
    pub artwork: Arc<ArtworkLoader>,
    /// Session-scoped atomic disk cache for suspended Layer 2 Main-page snapshots.
    pub page_cache: Arc<PageCache>,
    /// Intro / recap / credits times from online databases (setting `skip_lookup`).
    pub skips: Arc<skip_times::SkipLookup>,
    /// Subtitles from the internet for what the provider lacks (setting `online_subtitles`).
    pub online_subtitles: Arc<OnlineSubtitles>,
    /// Whether the player draws straight into the window's OpenGL context (zero-copy video). On at
    /// every start of the app; the UI clears it, for this run only, when the window has no OpenGL
    /// (known before the first video builds the player that reads it) or the player cannot use it.
    pub gl_video: Arc<std::sync::atomic::AtomicBool>,
    /// Whether the player presents on a surface of its own behind the window. The UI sets it once
    /// the window turns out to let that surface through; it needs `gl_video` as the way back. The
    /// player clears it when it does not work: it stays off until the app starts again.
    pub direct_video: Arc<std::sync::atomic::AtomicBool>,
}
