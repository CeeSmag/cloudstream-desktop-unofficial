//! Pure input, frame, and URL helpers for the live plugin settings UI surface.

use core_model::{SettingsUiFrame, SettingsUiInput, SettingsUiKeyModifiers};
use slint::{Image, Rgba8Pixel, SharedPixelBuffer};

/// What a key of the app's window means to a plugin's settings screen. `None` for a key that types
/// something: letters arrive as text, however they were typed.
pub(crate) fn key_use(
    text: &str,
    down: bool,
    modifiers: SettingsUiKeyModifiers,
) -> Option<SettingsUiInput> {
    // Alt Gr, with which many keyboards type "@" or "€", arrives as Ctrl and Alt together.
    let is_shortcut = (modifiers.ctrl != modifiers.alt) || modifiers.meta;
    let key = match named_key(text) {
        Some(name) => name.to_owned(),
        None if is_shortcut && !text.is_empty() => text.to_lowercase(),
        None => return None,
    };
    let text = String::new();
    Some(if down {
        SettingsUiInput::KeyDown {
            key,
            text,
            modifiers,
        }
    } else {
        SettingsUiInput::KeyUp {
            key,
            text,
            modifiers,
        }
    })
}

/// Converts a decoded RGBA8888 frame from the sidecar into a Slint [`Image`].
pub(crate) fn frame_to_image(frame: &SettingsUiFrame) -> Option<Image> {
    let expected = usize::try_from(frame.width)
        .ok()?
        .checked_mul(usize::try_from(frame.height).ok()?)?
        .checked_mul(4)?;
    if frame.rgba.len() != expected || expected == 0 {
        return None;
    }
    let buffer =
        SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(&frame.rgba, frame.width, frame.height);
    Some(Image::from_rgba8(buffer))
}

/// Extracts only the hostname of an `http://` or `https://` URL for the consent banner.
pub(crate) fn host_of_http_url(url: &str) -> Option<String> {
    let rest = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))?;
    let authority = rest.split(['/', '\\', '?', '#']).next().unwrap_or_default();
    let host_port = authority.rsplit('@').next().unwrap_or(authority);
    let host = host_port.split(':').next().unwrap_or_default().trim();
    if host.is_empty() {
        None
    } else {
        Some(host.to_owned())
    }
}

fn named_key(text: &str) -> Option<&'static str> {
    match text {
        "\u{0008}" => Some("backspace"),
        "\u{007f}" => Some("delete"),
        "\n" | "\r" => Some("enter"),
        "\t" => Some("tab"),
        "\u{001b}" => Some("escape"),
        "\u{f700}" => Some("up"),
        "\u{f701}" => Some("down"),
        "\u{f702}" => Some("left"),
        "\u{f703}" => Some("right"),
        "\u{f729}" => Some("home"),
        "\u{f72b}" => Some("end"),
        "\u{f72c}" => Some("pageup"),
        "\u{f72d}" => Some("pagedown"),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key_down(key: &str, modifiers: SettingsUiKeyModifiers) -> Option<SettingsUiInput> {
        Some(SettingsUiInput::KeyDown {
            key: key.to_owned(),
            text: String::new(),
            modifiers,
        })
    }

    #[test]
    fn keys_that_do_something_go_to_the_plugin_and_letters_arrive_as_text() {
        let none = SettingsUiKeyModifiers::default();
        assert_eq!(key_use("\u{0008}", true, none), key_down("backspace", none));
        assert_eq!(key_use("a", true, none), None);
        assert_eq!(key_use("", true, none), None);
        let up = SettingsUiInput::KeyUp {
            key: "enter".to_owned(),
            text: String::new(),
            modifiers: none,
        };
        assert_eq!(key_use("\n", false, none), Some(up));
    }

    #[test]
    fn shortcuts_go_to_the_plugin_but_alt_gr_types() {
        let ctrl = SettingsUiKeyModifiers {
            ctrl: true,
            ..SettingsUiKeyModifiers::default()
        };
        assert_eq!(key_use("A", true, ctrl), key_down("a", ctrl));
        let alt_gr = SettingsUiKeyModifiers { alt: true, ..ctrl };
        assert_eq!(key_use("@", true, alt_gr), None);
    }

    #[test]
    fn host_of_http_url_only_accepts_http_and_https_and_strips_paths() {
        assert_eq!(
            host_of_http_url("https://accounts.example.test/oauth?token=secret").as_deref(),
            Some("accounts.example.test")
        );
        // A browser goes to the first one.
        assert_eq!(
            host_of_http_url(r"https://evil.test\@good.test/").as_deref(),
            Some("evil.test")
        );
        assert_eq!(host_of_http_url("file:///etc/passwd"), None);
        assert_eq!(host_of_http_url("javascript:alert(1)"), None);
    }

    #[test]
    fn frame_to_image_validates_exact_rgba_byte_count() {
        let ok = SettingsUiFrame {
            x: 0,
            y: 0,
            width: 2,
            height: 1,
            rgba: vec![1, 2, 3, 255, 4, 5, 6, 255],
        };
        assert!(frame_to_image(&ok).is_some());
        let bad = SettingsUiFrame {
            x: 0,
            y: 0,
            width: 2,
            height: 2,
            rgba: vec![1, 2, 3, 255],
        };
        assert!(frame_to_image(&bad).is_none());
    }
}
