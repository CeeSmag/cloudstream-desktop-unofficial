//! No page may have the desktop ask the viewer for their camera. WebKitGTK does so as soon as a page lists
//! the devices, unless capture is off in the page's settings. `scripts/check_no_camera_request.py` shows
//! the same with the real browser; this test reads the sources, so that it also fails where there is none.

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
