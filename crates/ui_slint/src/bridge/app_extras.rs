//! Optional runtime extras injected by `app_shell` (not part of [`app_services::UiServices`]).

use std::path::PathBuf;
use std::time::Instant;

use app_services::CleanupHandle;

use super::webview_dialog::WebViewParts;

/// Asks for "delete all saved data" at the next start (built by the shell, which runs the wipe).
pub type WipeRequest = Box<dyn Fn() -> std::io::Result<()>>;

/// Switches the app's debug log files on or off (built by the shell, which owns the logger).
pub type DebugLogSwitch = Box<dyn Fn(bool) -> std::io::Result<()>>;

/// Keeps the OS display and system awake while a video is playing (built by the shell).
pub type KeepAwakeSwitch = Box<dyn Fn(bool)>;

/// Optional runtime extras that are not part of [`app_services::UiServices`].
#[derive(Default)]
pub struct AppExtras {
    /// Sidecar Cloudflare challenge watcher.
    pub cloudflare: Option<cloudflare_bridge::WatchHandle>,
    /// Shows a site's check in a window of its own instead of on the app's card.
    pub own_check_window: bool,
    /// Data directory for logs / updates.
    pub data_dir: Option<PathBuf>,
    /// Schedules the data wipe.
    pub request_wipe: Option<WipeRequest>,
    /// Settings > Updates & logs > "Write detailed logs".
    pub debug_logs: Option<DebugLogSwitch>,
    /// Coordinated post-Home, hourly, and manual storage cleanup scheduler.
    pub cleanup: Option<CleanupHandle>,
    /// Microsoft Edge WebView2 (Windows): the launch check and the install dialog.
    pub webview: Option<WebViewParts>,
    /// OS display/system wake-lock toggle driven by playback state.
    pub keep_awake: Option<KeepAwakeSwitch>,
    /// Shows a player's own picture surface behind the window; `None` where that is not possible.
    pub video_host: Option<Box<dyn player_api::DirectVideoHost>>,
    /// Shows the web pages of plugins' settings; `None` where that is not possible.
    pub page_browser: Option<plugin_pages::PageProgram>,
    /// When the program started, for the "Home shown" log line.
    pub launched_at: Option<Instant>,
}
