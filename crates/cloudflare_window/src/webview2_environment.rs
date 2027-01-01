//! The WebView2 environments the helper's windows open with (Windows).
//!
//! WebView2 shares a browser process tree between environments only when their user data folder
//! and options are identical, so options are built here and nowhere else: all verification windows
//! run in one tree, and all hidden pages of plugins in another (each keeps its own cookies through
//! a private named profile, see `webview2_resolve.rs`).

use std::path::Path;

use cloudflare_window::home_guard::HomeGuard;
use cloudflare_window::webview_memory::{
    browser_arguments, memory_level, Gpu, MemoryLevel, WindowUse, EXTRA_ARGUMENTS_VARIABLE,
};
use windows_webview::{
    EnvironmentOptions, MemoryUsageTargetLevel, PermissionKind, PermissionRequestedArgs,
    PermissionState, PreferredColorScheme, WebView, WebViewHost,
};

/// Options for every helper window: the browser profile folder (`--profile`) and the switches.
pub(crate) fn shared_options(profile: &Path) -> EnvironmentOptions {
    options(profile, "")
}

/// Options for a browser that a plugin can steer: a folder of its own, and so processes of its own,
/// whose every connection goes to the guard. The checks' browser goes straight to its sites, as an
/// ordinary browser does; it must never be opened with these.
pub(crate) fn guarded_options(folder: &Path, guard: &HomeGuard) -> EnvironmentOptions {
    options(folder, &guard.browser_switches())
}

fn options(folder: &Path, switches: &str) -> EnvironmentOptions {
    let extra = std::env::var(EXTRA_ARGUMENTS_VARIABLE).unwrap_or_default();
    let arguments = browser_arguments(&format!("{extra} {switches}"), Gpu::from_env());
    EnvironmentOptions::new()
        .user_data_folder(folder.to_string_lossy())
        .additional_browser_arguments(arguments)
}

/// Asks pages for their dark version, whatever Windows is set to: the app around them is dark. A
/// page that has none stays light.
pub(crate) fn prefer_dark(webview: &WebView) {
    let asked = webview
        .profile()
        .and_then(|profile| profile.set_preferred_color_scheme(PreferredColorScheme::Dark));
    if let Err(error) = asked {
        tracing::debug!(%error, "pages keep the colours Windows is set to");
    }
}

/// Refuses the page the camera and the microphone, without a question to the viewer: in a check they
/// might take it for a part of the check, and in a hidden page nobody sees it. The browser asks this
/// program, so nothing is added to the page. Everything else it may ask for is left as it was: playing
/// without a click goes the same way, and a hidden player may need that.
pub(crate) fn refuse_capture(host: &WebViewHost) -> windows_webview::Result<()> {
    let asked = |args: PermissionRequestedArgs| {
        if !matches!(
            args.kind(),
            PermissionKind::Camera | PermissionKind::Microphone
        ) {
            return;
        }
        if let Err(error) = args.set_state(PermissionState::Deny) {
            tracing::warn!(%error, "a page was not refused the camera or microphone");
        }
    };
    host.retain(host.webview().on_permission_requested(asked)?);
    Ok(())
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
