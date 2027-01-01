//! A site's check page belongs to the browser and the viewer: the app runs nothing in it and listens to
//! nothing it could say. In a viewer's own test every check with a script of ours in the page was
//! refused, and every one without passed. `scripts/check_verify_card.py` shows the same with a real
//! browser (`check_verify_picture.py` on Linux); this test reads the sources, so that it also fails where there is none.

/// The files that open and follow a check's page, on Windows and on Linux.
const CHECK_SOURCES: [(&str, &str); 10] = [
    ("site_window.rs", include_str!("../src/site_window.rs")),
    (
        "site_window_view.rs",
        include_str!("../src/site_window_view.rs"),
    ),
    (
        "webview2_browser.rs",
        include_str!("../src/webview2_browser.rs"),
    ),
    (
        "webview2_protocol.rs",
        include_str!("../src/webview2_protocol.rs"),
    ),
    (
        "webview2_reports.rs",
        include_str!("../src/webview2_reports.rs"),
    ),
    (
        "webkit_browser.rs",
        include_str!("../src/webkit_browser.rs"),
    ),
    (
        "webkit_navigation.rs",
        include_str!("../src/webkit_navigation.rs"),
    ),
    ("check_window.rs", include_str!("../src/check_window.rs")),
    (
        "picture_window.rs",
        include_str!("../src/picture_window.rs"),
    ),
    ("picture_input.rs", include_str!("../src/picture_input.rs")),
];

/// Every way to put a script into a page, or to hear what a script in it says.
const WAYS_IN: [&str; 9] = [
    "add_script_to_execute_on_document_created",
    "addScriptToEvaluateOnNewDocument",
    "on_web_message_received",
    "add_host_object",
    "Runtime.",
    "UserScript",
    "user_content_manager",
    "script_message",
    "DOM.",
];

#[test]
fn no_script_goes_into_a_check_page_and_none_is_listened_to() {
    for (file, source) in CHECK_SOURCES {
        for way in WAYS_IN {
            assert!(!source.contains(way), "{file} uses {way}");
        }
    }
}

/// Two scripts are left, and neither runs in a check's page: the browser is asked who it is in the empty
/// page before the first navigation, and a site that let it in answers the plugin's requests.
#[test]
fn scripts_run_only_before_and_after_the_check() {
    let runs = |name: &str, call: &str| {
        let source = CHECK_SOURCES.iter().find(|(file, _)| *file == name);
        source.map(|(_, source)| source.matches(call).count())
    };
    assert_eq!(runs("webview2_browser.rs", "execute_script("), Some(2));
    assert_eq!(runs("webview2_protocol.rs", "execute_script("), Some(0));
    assert_eq!(runs("webview2_reports.rs", "execute_script("), Some(0));
    assert_eq!(runs("webkit_browser.rs", "eval_javascript("), Some(1));
    assert_eq!(runs("site_window.rs", ".evaluate("), Some(0));
    let (_, window) = CHECK_SOURCES[0];
    let window = window.split_whitespace().collect::<Vec<_>>().join(" ");
    for condition in [
        "BrowserEvent::Ready if matches!(self.phase, Phase::Loading) => self.view.identify()",
        "(matches!(self.phase, Phase::Passed) && origin == &self.target.origin()",
    ] {
        assert!(window.contains(condition), "{condition}");
    }
}

/// The page that is drawn in the app's card gets the viewer's mouse and keys, and no script either.
#[test]
fn no_script_runs_in_a_page_that_is_drawn_in_the_card() {
    let drawn = ["check_window.rs", "picture_window.rs", "picture_input.rs"];
    let sources = CHECK_SOURCES
        .iter()
        .filter(|(file, _)| drawn.contains(file));
    let scripted = sources.filter(|(_, source)| source.contains("_javascript"));
    assert_eq!(scripted.count(), 0);
}
