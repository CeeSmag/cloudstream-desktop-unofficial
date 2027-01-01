//! Memory rules for the helper's browser (pure, tested on every platform).
//!
//! WebView2 runs one browser process tree (browser, GPU, network, utility and renderer processes)
//! per user data folder and set of options. All site checks therefore open with the same folder and
//! the same [`browser_arguments`] and share one tree. Plugins' hidden pages share a second one,
//! which runs only while there are any: its connections go through the guard (`home_guard`), and a
//! check's must not. A hidden page keeps its own cookies and storage through a private named profile
//! ([`resolve_profile_name`]) instead of a folder of its own, which used to start a tree per page.
//!
//! On Linux (WebKitGTK 4.1), the rules here choose the shared context's cache model
//! ([`webkit_cache_mode`]), GPU hardware acceleration policy ([`webkit_gpu_policy`]), pre-init
//! environment overrides ([`webkit_gpu_env`]), and per-view settings ([`webkit_page_settings`]).

/// Chromium features the helper never uses, each holding memory or starting work in the
/// background: a renderer started in advance for the next site, pages kept for Back, SmartScreen
/// look-ups, translation, page hints, autofill uploads and casting.
pub const DISABLED_FEATURES: &[&str] = &[
    "SpareRendererForSitePerProcess",
    "BackForwardCache",
    "msSmartScreenProtection",
    "Translate",
    "OptimizationHints",
    "AutofillServerCommunication",
    "MediaRouter",
];

/// Other switches for the same reason: no background requests of the browser's own.
pub const SWITCHES: &[&str] = &["--disable-background-networking"];

/// Switches that turn the GPU off: pages draw in software. The GPU process was the largest single
/// part of the helper (about 64 MiB of commit), and the helper only shows small check pages.
pub const GPU_OFF_SWITCHES: &[&str] = &["--disable-gpu", "--disable-gpu-compositing"];

/// Cross-platform environment variable that gives the helper its GPU back (`on`), the way back if
/// a site's check ever needs it. Anything else, or nothing, keeps it off.
pub const VERIFY_GPU_VARIABLE: &str = "CS_VERIFY_GPU";

/// Legacy Windows environment variable alias for [`VERIFY_GPU_VARIABLE`] (`on`).
pub const GPU_VARIABLE: &str = "CS_WEBVIEW2_GPU";

/// Whether the helper's browser may use the GPU.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Gpu {
    /// Software drawing, the default ([`GPU_OFF_SWITCHES`]).
    Off,
    /// The browser's usual GPU drawing.
    On,
}

impl Gpu {
    /// The choice from [`VERIFY_GPU_VARIABLE`] / [`GPU_VARIABLE`]'s value: `on` (any case, spaces
    /// around ignored) is [`Gpu::On`], anything else [`Gpu::Off`].
    pub fn from_setting(value: Option<&str>) -> Self {
        match value {
            Some(text) if text.trim().eq_ignore_ascii_case("on") => Self::On,
            _ => Self::Off,
        }
    }

    /// Reads the GPU choice from `primary` ([`VERIFY_GPU_VARIABLE`]), falling back to `fallback`
    /// ([`GPU_VARIABLE`]) when `primary` is unset or blank.
    pub fn from_env_values(primary: Option<&str>, fallback: Option<&str>) -> Self {
        match primary.map(str::trim).filter(|text| !text.is_empty()) {
            Some(value) => Self::from_setting(Some(value)),
            None => Self::from_setting(fallback),
        }
    }

    /// Reads [`VERIFY_GPU_VARIABLE`], falling back to [`GPU_VARIABLE`].
    pub fn from_env() -> Self {
        let primary = std::env::var(VERIFY_GPU_VARIABLE).ok();
        let fallback = std::env::var(GPU_VARIABLE).ok();
        Self::from_env_values(primary.as_deref(), fallback.as_deref())
    }
}

/// Environment variable with extra browser switches, for measuring a candidate before it is
/// adopted (`--disable-gpu`, `--renderer-process-limit=2`...). Developer use only.
pub const EXTRA_ARGUMENTS_VARIABLE: &str = "CS_WEBVIEW2_EXTRA_ARGS";

const DISABLE_FEATURES: &str = "--disable-features=";

/// The browser's command-line switches: [`SWITCHES`], [`GPU_OFF_SWITCHES`] unless `gpu` is on,
/// one `--disable-features` list (Chromium only reads the last one, so features from `extra` are
/// merged into it, never repeated) and the other switches of `extra` once each, in order.
pub fn browser_arguments(extra: &str, gpu: Gpu) -> String {
    let mut features: Vec<&str> = DISABLED_FEATURES.to_vec();
    let mut switches: Vec<&str> = SWITCHES.to_vec();
    if gpu == Gpu::Off {
        switches.extend_from_slice(GPU_OFF_SWITCHES);
    }
    for word in extra.split_whitespace() {
        if let Some(list) = word.strip_prefix(DISABLE_FEATURES) {
            for feature in list.split(',').filter(|name| !name.is_empty()) {
                if !features.contains(&feature) {
                    features.push(feature);
                }
            }
        } else if !switches.contains(&word) {
            switches.push(word);
        }
    }
    let mut arguments = switches.join(" ");
    arguments.push(' ');
    arguments.push_str(DISABLE_FEATURES);
    arguments.push_str(&features.join(","));
    arguments
}

/// Longest profile name WebView2 accepts.
const MAX_PROFILE_NAME: usize = 64;
/// Characters of the request id kept in the name, so a log or a profile list says which resolve.
const KEPT_ID_CHARS: usize = 32;

/// The private WebView2 profile of the resolve `id`: only characters WebView2 allows, at most 64,
/// never ending in a dot or a space, and different for different ids (the name ends with a
/// fingerprint of the whole id, since the readable part is shortened and cleaned).
pub fn resolve_profile_name(id: &str) -> String {
    let readable: String = id
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .take(KEPT_ID_CHARS)
        .collect();
    let name = format!("resolve-{readable}-{:016x}", fingerprint(id));
    debug_assert!(name.len() <= MAX_PROFILE_NAME);
    name
}

/// 64-bit FNV-1a: stable across runs and platforms.
fn fingerprint(text: &str) -> u64 {
    text.bytes().fold(0xcbf2_9ce4_8422_2325, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
    })
}

/// How much memory a WebView2 page should aim for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MemoryLevel {
    /// The browser's usual behaviour.
    Normal,
    /// Trim what the page holds; it keeps running, possibly slower.
    Low,
}

/// What a helper window is doing, as far as its memory is concerned.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WindowUse {
    /// A hidden `WebViewResolver` page: nobody ever sees it.
    Resolve,
    /// A verification page being checked or shown to the viewer.
    Working,
    /// A verification window gone quiet (moved to its small page after the check).
    Quiet,
}

/// The memory level for a window in `use_`: only a verification page at work keeps the usual level
/// (a check may need the viewer, and a slower page would keep them waiting).
pub fn memory_level(use_: WindowUse) -> MemoryLevel {
    match use_ {
        WindowUse::Working => MemoryLevel::Normal,
        WindowUse::Resolve | WindowUse::Quiet => MemoryLevel::Low,
    }
}

/// Cache model for the helper's shared WebKitGTK context on Linux.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WebKitCacheMode {
    /// Disables WebKit's in-memory and disk resource caches (`WEBKIT_CACHE_MODEL_DOCUMENT_VIEWER`).
    DocumentViewer,
    /// WebKit's default browsing caches (`WEBKIT_CACHE_MODEL_WEB_BROWSER`).
    WebBrowser,
}

/// Cache model for the helper's shared WebKitGTK context: the helper only shows short verification
/// checks and hidden resolves, so disabling resource caches saves memory without hurting checks.
pub fn webkit_cache_mode() -> WebKitCacheMode {
    WebKitCacheMode::DocumentViewer
}

/// Hardware acceleration policy for a WebKitGTK view on Linux.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WebKitGpuPolicy {
    /// Software rendering (`WEBKIT_HARDWARE_ACCELERATION_POLICY_NEVER`).
    Never,
    /// Usual GPU rendering (`WEBKIT_HARDWARE_ACCELERATION_POLICY_ALWAYS`; `ON_DEMAND` is
    /// deprecated in WebKitGTK 2.40+ and aliases `ALWAYS` with a runtime warning).
    Always,
}

/// WebKitGTK hardware acceleration policy corresponding to `gpu`.
pub fn webkit_gpu_policy(gpu: Gpu) -> WebKitGpuPolicy {
    match gpu {
        Gpu::Off => WebKitGpuPolicy::Never,
        Gpu::On => WebKitGpuPolicy::Always,
    }
}

/// WebKitGTK process environment overrides applied before GTK/WebKit initializes when GPU is off.
pub const WEBKIT_GPU_OFF_ENV: &[(&str, &str)] = &[
    ("WEBKIT_DISABLE_DMABUF_RENDERER", "1"),
    ("GDK_GL", "disable"),
];

/// Environment overrides to apply before WebKitGTK initializes for `gpu`.
pub fn webkit_gpu_env(gpu: Gpu) -> &'static [(&'static str, &'static str)] {
    match gpu {
        Gpu::Off => WEBKIT_GPU_OFF_ENV,
        Gpu::On => &[],
    }
}

/// Pure WebKitGTK per-view settings chosen from [`WindowUse`] and [`Gpu`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WebKitPageSettings {
    /// Back/forward page cache (always off; the helper never navigates back).
    pub page_cache: bool,
    /// Speculative DNS prefetching (off).
    pub dns_prefetching: bool,
    /// Animated smooth scrolling (off).
    pub smooth_scrolling: bool,
    /// Touchpad back/forward navigation gestures (off).
    pub back_forward_gestures: bool,
    /// Legacy WebSQL database (off).
    pub html5_database: bool,
    /// Legacy offline application cache (off).
    pub offline_app_cache: bool,
    /// Automatic image loading (on for interactive checks, off for hidden/quiet views).
    pub auto_load_images: bool,
    /// WebGL (kept on for active checks, off for hidden/quiet views).
    pub webgl: bool,
    /// WebAudio (kept on for active checks, off for hidden/quiet views).
    pub webaudio: bool,
    /// Mute audio output for hidden resolves and quiet verification windows.
    pub muted: bool,
    /// Camera, microphone and screen capture (always off). On, as WebKitGTK has it by default, a page
    /// that only lists the devices makes WebKit ask the desktop for the camera, before any permission
    /// signal the app could refuse.
    pub media_stream: bool,
    /// Calls between browsers (WebRTC; off for plugins' hidden pages). WebKitGTK does not send them
    /// through the page's proxy: a page that a plugin steers would go around `home_guard` to any
    /// computer in the viewer's network, and learn this one's addresses there. A site's check keeps
    /// them, as in an ordinary browser.
    pub webrtc: bool,
    /// Hardware acceleration policy.
    pub gpu_policy: WebKitGpuPolicy,
}

/// Pure WebKitGTK settings decision for one view in `use_` with `gpu`.
pub fn webkit_page_settings(use_: WindowUse, gpu: Gpu) -> WebKitPageSettings {
    let interactive = matches!(use_, WindowUse::Working);
    WebKitPageSettings {
        page_cache: false,
        dns_prefetching: false,
        smooth_scrolling: false,
        back_forward_gestures: false,
        html5_database: false,
        offline_app_cache: false,
        auto_load_images: interactive,
        webgl: interactive,
        webaudio: interactive,
        muted: !interactive,
        media_stream: false,
        webrtc: !matches!(use_, WindowUse::Resolve),
        gpu_policy: webkit_gpu_policy(gpu),
    }
}

/// Hard ceiling on simultaneous hidden `WebViewResolver` windows even on high-end budgets.
/// Each concurrent resolve spawns its own renderer process on Linux WebKitGTK (100-250 MiB on
/// heavy embed pages), so capping parallelism avoids multi-hundred-MiB opening bursts.
pub const MAX_CONCURRENT_RESOLVES: usize = 2;

/// Maximum concurrent hidden `WebViewResolver` windows for a helper budget of `max_windows`:
/// 1 on low-end budgets (`<= 2`) and [`MAX_CONCURRENT_RESOLVES`] on larger budgets.
pub fn max_concurrent_resolves(max_windows: usize) -> usize {
    if max_windows <= 2 {
        1
    } else {
        MAX_CONCURRENT_RESOLVES
    }
}

#[cfg(test)]
#[path = "webview_memory_tests.rs"]
mod tests;
