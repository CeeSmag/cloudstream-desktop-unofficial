//! How a challenge page tells that its box is there to be ticked (pure).
//!
//! Cloudflare's widget is a frame of its own that reports to the page around it. Most checks pass
//! without the viewer; `interactiveBegin` is what the widget says when it wants a click. The page
//! is listened to and scrolled to its box, which a small card would else leave out of view;
//! nothing in it is changed or answered for the viewer.

/// Runs in every page before the page's own scripts: brings the widget into view once it wants a
/// click, keeps it there when the card changes size, and passes the request on.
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
    if (!event.data || event.data.event !== 'interactiveBegin') return;
    wanted = true;
    bringIntoView();
    app.postMessage('box-appeared');
  }, true);
  window.addEventListener('resize', () => { if (wanted) bringIntoView(); });
})();"#;

/// True when `message` (JSON, as the browser hands it over) says that the box is there.
pub fn is_box_message(message: &str) -> bool {
    message == r#""box-appeared""#
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_scripts_own_word_counts() {
        assert!(is_box_message(r#""box-appeared""#));
        for other in [
            "",
            "box-appeared",
            r#""box""#,
            r#"{"event":"box-appeared"}"#,
        ] {
            assert!(!is_box_message(other), "{other}");
        }
    }

    #[test]
    fn the_script_hears_only_cloudflares_widget_and_answers_nothing() {
        assert!(WATCH_SCRIPT.contains("event.origin !== 'https://challenges.cloudflare.com'"));
        assert!(WATCH_SCRIPT.contains("'box-appeared'"));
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
