//! Pure input, frame, and URL helpers for the live plugin settings UI surface.

use core_model::{SettingsUiFrame, SettingsUiInput, SettingsUiKeyModifiers};
use slint::{Image, Rgba8Pixel, SharedPixelBuffer};

/// Maps a Slint key event string + modifier flags to a sidecar [`SettingsUiInput`].
pub(crate) fn map_key_event(
    text: &str,
    down: bool,
    modifiers: SettingsUiKeyModifiers,
) -> Option<SettingsUiInput> {
    if let Some(name) = named_key(text) {
        return Some(if down {
            SettingsUiInput::KeyDown {
                key: name.to_owned(),
                text: String::new(),
                modifiers,
            }
        } else {
            SettingsUiInput::KeyUp {
                key: name.to_owned(),
                text: String::new(),
                modifiers,
            }
        });
    }
    if text.is_empty() {
        return None;
    }
    if modifiers.ctrl || modifiers.alt || modifiers.meta {
        let lower = text.to_ascii_lowercase();
        return Some(if down {
            SettingsUiInput::KeyDown {
                key: lower,
                text: String::new(),
                modifiers,
            }
        } else {
            SettingsUiInput::KeyUp {
                key: lower,
                text: String::new(),
                modifiers,
            }
        });
    }
    if down {
        Some(SettingsUiInput::Text(text.to_owned()))
    } else {
        None
    }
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
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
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

    #[test]
    fn map_key_event_translates_special_keys_and_plain_text() {
        let none = SettingsUiKeyModifiers::default();
        assert_eq!(
            map_key_event("\u{0008}", true, none),
            Some(SettingsUiInput::KeyDown {
                key: "backspace".to_owned(),
                text: String::new(),
                modifiers: none,
            })
        );
        assert_eq!(
            map_key_event("a", true, none),
            Some(SettingsUiInput::Text("a".to_owned()))
        );
        assert_eq!(map_key_event("a", false, none), None);
        let ctrl = SettingsUiKeyModifiers { ctrl: true, ..none };
        assert_eq!(
            map_key_event("A", true, ctrl),
            Some(SettingsUiInput::KeyDown {
                key: "a".to_owned(),
                text: String::new(),
                modifiers: ctrl,
            })
        );
    }

    #[test]
    fn host_of_http_url_only_accepts_http_and_https_and_strips_paths() {
        assert_eq!(
            host_of_http_url("https://accounts.example.test/oauth?token=secret").as_deref(),
            Some("accounts.example.test")
        );
        assert_eq!(host_of_http_url("file:///etc/passwd"), None);
        assert_eq!(host_of_http_url("javascript:alert(1)"), None);
    }

    #[test]
    fn frame_to_image_validates_exact_rgba_byte_count() {
        let ok = SettingsUiFrame {
            width: 2,
            height: 1,
            rgba: vec![1, 2, 3, 255, 4, 5, 6, 255],
        };
        assert!(frame_to_image(&ok).is_some());
        let bad = SettingsUiFrame {
            width: 2,
            height: 2,
            rgba: vec![1, 2, 3, 255],
        };
        assert!(frame_to_image(&bad).is_none());
    }
}
