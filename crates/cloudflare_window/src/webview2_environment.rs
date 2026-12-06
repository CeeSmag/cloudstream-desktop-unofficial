//! The one WebView2 environment every helper window opens with (Windows).
//!
//! WebView2 shares a browser process tree between environments only when their user data folder
//! and options are identical, so options are built here and nowhere else: verification windows
//! and hidden resolves then run in one tree (a resolve keeps its own cookies through a private
//! named profile, see `webview2_resolve.rs`).

use std::path::Path;

use cloudflare_window::webview_memory::{
    browser_arguments, memory_level, Gpu, MemoryLevel, WindowUse, EXTRA_ARGUMENTS_VARIABLE,
    GPU_VARIABLE,
};
use windows_webview::{EnvironmentOptions, MemoryUsageTargetLevel, WebView};

/// Options for every helper window: the browser profile folder (`--profile`) and the switches.
pub(crate) fn shared_options(profile: &Path) -> EnvironmentOptions {
    let extra = std::env::var(EXTRA_ARGUMENTS_VARIABLE).unwrap_or_default();
    let gpu = Gpu::from_setting(std::env::var(GPU_VARIABLE).ok().as_deref());
    EnvironmentOptions::new()
        .user_data_folder(profile.to_string_lossy())
        .additional_browser_arguments(browser_arguments(&extra, gpu))
}

/// Asks the page to hold the memory its use calls for. A runtime too old for it keeps its usual
/// behaviour: nothing to report beyond debug.
pub(crate) fn set_memory_use(webview: &WebView, use_: WindowUse) {
    let level = match memory_level(use_) {
        MemoryLevel::Normal => MemoryUsageTargetLevel::Normal,
        MemoryLevel::Low => MemoryUsageTargetLevel::Low,
    };
    if let Err(error) = webview.set_memory_usage_target_level(level) {
        tracing::debug!(%error, ?use_, "could not set the WebView2 memory level");
    }
}
