//! How a challenge page tells that its box is there to be ticked (pure).
//!
//! Cloudflare's widget is a frame of its own that reports to the page around it. Most checks pass
//! without the viewer; `interactiveBegin` is what the widget says when it wants a click, and
//! `interactiveEnd` that it got one. The page is listened to and scrolled to its box, which a small
//! card would else leave out of view; nothing in it is changed or answered for the viewer.

/// Runs in every page before the page's own scripts: brings the widget into view once it wants a
/// click, keeps it there when the card changes size, and passes on that the box is there and that it
/// was answered.
///
/// The widget's own frame is hidden from the page's scripts; the field for its answer is not, and
/// lies right beside it.
pub const WATCH_SCRIPT: &str = r#"(() => {
  const app = window === window.top && window.chrome && window.chrome.webview;
  if (!app) return;
  let wanted = false;
  const bringIntoView = () => {
    const field = document.querySelector('[name="cf-turnstile-response"]');
    const place = field && field.parentElement;
    if (place) place.scrollIntoView({ block: 'center', behavior: 'instant' });
  };
  window.addEventListener('message', (event) => {
    if (event.origin !== 'https://challenges.cloudflare.com') return;
    const word = event.data && event.data.event;
    if (word === 'interactiveEnd') app.postMessage('box-answered');
    if (word !== 'interactiveBegin') return;
    wanted = true;
    bringIntoView();
    app.postMessage('box-appeared');
  }, true);
  window.addEventListener('resize', () => { if (wanted) bringIntoView(); });
})();"#;

/// What the widget reports, by name. Its reports can carry the answer's token, so only these names
/// leave the page, and a failure's short number. Of its box [`WATCH_SCRIPT`] tells.
const WIDGET_EVENTS: [&str; 16] = [
    "init",
    "translationInit",
    "languageUnsupported",
    "reject",
    "overrunBegin",
    "overrunEnd",
    "complete",
    "fail",
    "interactiveTimeout",
    "tokenExpired",
    "widgetStale",
    "refreshRequest",
    "reloadRequest",
    "reloadApiJsRequest",
    "feedbackInit",
    "turnstileResults",
];

/// Something the widget reported.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WidgetReport {
    /// One of a fixed list of names, never the page's text.
    pub event: &'static str,
    /// Cloudflare's number for why the check failed.
    pub code: Option<u32>,
}

/// Runs beside [`WATCH_SCRIPT`] only while the detailed log is on: passes on the names of the widget's
/// reports. It listens and does nothing else.
pub fn report_script() -> String {
    let known = WIDGET_EVENTS.map(|name| format!("'{name}'")).join(", ");
    format!(
        r#"(() => {{
  const app = window === window.top && window.chrome && window.chrome.webview;
  if (!app) return;
  const known = [{known}];
  window.addEventListener('message', (event) => {{
    if (event.origin !== 'https://challenges.cloudflare.com') return;
    const word = event.data && event.data.event;
    if (!known.includes(word)) return;
    const code = word === 'fail' ? String(event.data.code) : '';
    app.postMessage('widget:' + word + (/^[0-9]{{1,8}}$/.test(code) ? ':' + code : ''));
  }}, true);
}})();"#
    )
}

/// Reads `message` as one of the widget's reports; None for anything else a page may say.
pub fn widget_report(message: &str) -> Option<WidgetReport> {
    let words = message.strip_prefix(r#""widget:"#)?.strip_suffix('"')?;
    let (name, code) = match words.split_once(':') {
        Some((name, code)) if (1..=8).contains(&code.len()) => (name, Some(code.parse().ok()?)),
        Some(_) => return None,
        None => (words, None),
    };
    let event = WIDGET_EVENTS.into_iter().find(|known| *known == name)?;
    if code.is_some() && event != "fail" {
        return None;
    }
    Some(WidgetReport { event, code })
}

/// What the page says about its box.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BoxWord {
    /// It is there to be ticked.
    Appeared,
    /// The viewer answered it.
    Answered,
}

/// Reads `message` (JSON, as the browser hands it over); None for anything else a page may say.
pub fn box_word(message: &str) -> Option<BoxWord> {
    match message {
        r#""box-appeared""# => Some(BoxWord::Appeared),
        r#""box-answered""# => Some(BoxWord::Answered),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_scripts_own_words_count() {
        assert_eq!(box_word(r#""box-appeared""#), Some(BoxWord::Appeared));
        assert_eq!(box_word(r#""box-answered""#), Some(BoxWord::Answered));
        for other in [
            "",
            "box-appeared",
            r#""box""#,
            r#"{"event":"box-appeared"}"#,
        ] {
            assert_eq!(box_word(other), None, "{other}");
        }
    }

    #[test]
    fn a_report_is_a_known_name_and_at_most_a_short_number() {
        let report = |event, code| Some(WidgetReport { event, code });
        assert_eq!(widget_report(r#""widget:init""#), report("init", None));
        assert_eq!(
            widget_report(r#""widget:fail:600010""#),
            report("fail", Some(600_010))
        );
        for other in [
            r#""widget:SECRET""#,
            r#""widget:complete:SECRET""#,
            r#""widget:fail:123456789""#,
            r#""widget:fail:""#,
            r#""widget:complete:1234""#,
            r#""widget:""#,
            "widget:init",
            r#"{"event":"init"}"#,
        ] {
            assert_eq!(widget_report(other), None, "{other}");
        }
    }

    #[test]
    fn the_report_script_only_listens() {
        let script = report_script();
        assert!(script.contains("event.origin !== 'https://challenges.cloudflare.com'"));
        for name in WIDGET_EVENTS {
            assert!(script.contains(&format!("'{name}'")), "{name}");
        }
        for touch in [
            "click",
            "dispatchEvent",
            "focus",
            ".value",
            "defineProperty",
            ".token",
            "document",
            "scroll",
        ] {
            assert!(!script.contains(touch), "{touch}");
        }
    }

    #[test]
    fn the_script_hears_only_cloudflares_widget_and_answers_nothing() {
        assert!(WATCH_SCRIPT.contains("event.origin !== 'https://challenges.cloudflare.com'"));
        assert!(WATCH_SCRIPT.contains("'box-appeared'"));
        assert!(WATCH_SCRIPT.contains("'box-answered'"));
        for touch in [
            "click",
            "dispatchEvent",
            "focus",
            ".value",
            "defineProperty",
        ] {
            assert!(!WATCH_SCRIPT.contains(touch), "{touch}");
        }
    }
}
