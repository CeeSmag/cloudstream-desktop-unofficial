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
