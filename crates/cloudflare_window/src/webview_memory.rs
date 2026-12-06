//! Memory rules for the helper's WebView2 browser (pure, tested on every platform).
//!
//! WebView2 runs one browser process tree (browser, GPU, network, utility and renderer processes)
//! per user data folder and set of options. Every window of the helper therefore opens with the
//! same folder and the same [`browser_arguments`], so they all share one tree; a hidden resolve
//! keeps its own cookies and storage through a private named profile ([`resolve_profile_name`])
//! instead of a folder of its own, which used to start a whole tree per resolve.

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

/// Environment variable that gives the helper its GPU back (`on`), the way back if a site's check
/// ever needs it. Anything else, or nothing, keeps it off.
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
    /// The choice from [`GPU_VARIABLE`]'s value: `on` (any case, spaces around ignored) is
    /// [`Gpu::On`], anything else [`Gpu::Off`].
    pub fn from_setting(value: Option<&str>) -> Self {
        match value {
            Some(text) if text.trim().eq_ignore_ascii_case("on") => Self::On,
            _ => Self::Off,
        }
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

#[cfg(test)]
#[path = "webview_memory_tests.rs"]
mod tests;
