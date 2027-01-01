//! No page may have the viewer asked for their camera or microphone. WebKitGTK has the desktop ask for the
//! camera as soon as a page lists the devices, unless capture is off in the page's settings;
//! `scripts/check_no_camera_request.py` shows the same with the real browser. WebView2 asks the viewer when
//! a page wants one of them, unless this program answers first. This test reads the sources, so that it
//! also fails where there is no such browser.

use std::path::{Path, PathBuf};

const ENVIRONMENT: &str = include_str!("../src/webkit_environment.rs");
/// The other files that handle WebKit's pages.
const OTHERS: [(&str, &str); 3] = [
    (
        "webkit_browser.rs",
        include_str!("../src/webkit_browser.rs"),
    ),
    (
        "webkit_navigation.rs",
        include_str!("../src/webkit_navigation.rs"),
    ),
    (
        "webkit_resolve.rs",
        include_str!("../src/webkit_resolve.rs"),
    ),
];

#[test]
fn every_page_has_capture_turned_off() {
    assert!(ENVIRONMENT.contains("set_enable_media_stream(chosen.media_stream)"));
    let made = ENVIRONMENT.matches("WebView::builder()").count();
    let set_up = ENVIRONMENT.matches("attach_view(container, &view,").count();
    assert!(made > 0);
    assert_eq!(made, set_up, "every page gets the settings");
    for (file, source) in OTHERS {
        assert!(!source.contains("WebView::builder()"), "{file}");
        assert!(!source.contains("WebView::new"), "{file}");
    }
}

/// WebKitGTK does not send a call through the page's proxy, so it would go around the guard of the
/// viewer's own network. `scripts/check_resolve_pages.py` shows it with the real browser.
#[test]
fn calls_are_turned_off_where_the_settings_say_so() {
    let source = ENVIRONMENT.split_whitespace().collect::<String>();
    assert!(source.contains("if!chosen.webrtc{"));
    assert!(source.contains("settings.set_enable_webrtc(false);"));
}

/// Turning WebRTC on turns capture on with it.
#[test]
fn nothing_turns_capture_on_again() {
    let sources = OTHERS.iter().map(|(_, source)| *source);
    for source in sources.chain([ENVIRONMENT]) {
        assert!(!source.contains("set_enable_webrtc(true)"));
        assert!(!source.contains("set_enable_media_stream(true)"));
    }
}

/// Windows: WebView2 asks this program first, and the viewer if it does not answer. Each file that opens
/// a browser refuses capture in what it does before the first page.
#[test]
fn every_windows_page_is_refused_capture() {
    // The pages in a plugin's settings are refused everything (`tab_events.rs::harden`).
    let refusals = [
        ("webview2_browser.rs", "refuse_capture(&native)?;"),
        ("webview2_resolve.rs", "refuse_capture(&native)?;"),
        ("pages/popup.rs", "harden(&host)?;"),
        ("pages/tab.rs", "tab_events::prepare("),
    ];
    for (file, refusal) in refusals {
        let source = read(file);
        assert!(source.contains(".create_for_hwnd("), "{file} opens none");
        assert!(source.contains(refusal), "{file} does not refuse capture");
    }
    // The plugins' cookies are read through a browser that never has a page.
    assert!(!read("pages/cookies.rs").contains(".navigate("));
    let opening = ["", "pages"].map(files_that_open_a_browser).concat();
    assert_eq!(opening.len(), refusals.len() + 1, "{opening:?}");
}

#[test]
fn the_refusals_are_for_the_camera_and_the_microphone() {
    let shared = read("webview2_environment.rs");
    let refusal = shared.split("fn refuse_capture(").nth(1);
    let refusal = refusal.and_then(|rest| rest.split("\n}\n").next());
    let refusal = refusal.expect("the refusal");
    for needed in [
        "on_permission_requested(",
        "PermissionKind::Camera",
        "PermissionKind::Microphone",
        "set_state(PermissionState::Deny)",
    ] {
        assert!(refusal.contains(needed), "{needed}");
    }
    let plugins = read("pages/tab_events.rs");
    assert!(plugins.contains("set_state(PermissionState::Deny)"));
    assert!(plugins.contains("harden(host)?;"));
}

fn sources() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("src")
}

/// Empty for a file that is not there, in which nothing is found.
fn read(file: &str) -> String {
    std::fs::read_to_string(sources().join(file)).unwrap_or_default()
}

fn files_that_open_a_browser(folder: &str) -> Vec<PathBuf> {
    let files = std::fs::read_dir(sources().join(folder));
    let paths = files
        .into_iter()
        .flatten()
        .flatten()
        .map(|file| file.path());
    let opens = |path: &PathBuf| {
        std::fs::read_to_string(path).is_ok_and(|source| source.contains(".create_for_hwnd("))
    };
    paths.filter(opens).collect()
}
