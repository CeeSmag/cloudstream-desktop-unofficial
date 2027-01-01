//! What the viewer does in a site's page that the app draws, in the page's own terms (pure).

use cloudflare_bridge::{PageKey, PagePoint};

/// The pixel of a picture of `size` at `spot`: 0 to 1 from the left and from the top.
pub(crate) fn pixel_at(spot: (f32, f32), size: (u32, u32)) -> PagePoint {
    PagePoint {
        x: pixel_along(spot.0, size.0),
        y: pixel_along(spot.1, size.1),
    }
}

#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_precision_loss
)] // a picture's side is at most a few thousand pixels, and the result is bounded by it
fn pixel_along(part: f32, length: u32) -> u32 {
    let pixel = (part.clamp(0.0, 1.0) * length as f32) as u32;
    pixel.min(length.saturating_sub(1))
}

/// The key the app's window calls `text`. None for one that does nothing by itself, such as Shift.
pub(crate) fn page_key(text: &str) -> Option<PageKey> {
    let mut letters = text.chars();
    let letter = letters.next().filter(|_| letters.next().is_none())?;
    Some(match letter {
        '\u{0008}' => PageKey::Backspace,
        '\u{007f}' => PageKey::Delete,
        '\n' | '\r' => PageKey::Enter,
        // Shift and Tab arrive as a key of their own.
        '\t' | '\u{0019}' => PageKey::Tab,
        '\u{f700}' => PageKey::Up,
        '\u{f701}' => PageKey::Down,
        '\u{f702}' => PageKey::Left,
        '\u{f703}' => PageKey::Right,
        '\u{f729}' => PageKey::Home,
        '\u{f72b}' => PageKey::End,
        '\u{f72c}' => PageKey::PageUp,
        '\u{f72d}' => PageKey::PageDown,
        // The window's names for its other keys.
        '\u{f700}'..='\u{f8ff}' => return None,
        letter if letter.is_control() => return None,
        letter => PageKey::Text(letter),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_spot_on_the_card_is_a_pixel_of_the_picture() {
        let at = |x, y| {
            let point = pixel_at((x, y), (420, 400));
            (point.x, point.y)
        };
        assert_eq!(at(0.0, 0.0), (0, 0));
        assert_eq!(at(0.5, 0.25), (210, 100));
        assert_eq!(at(1.0, 1.0), (419, 399));
        assert_eq!(
            at(-3.0, 7.0),
            (0, 399),
            "the pointer left with the button held"
        );
        assert_eq!(at(f32::NAN, 0.0), (0, 0));
    }

    #[test]
    fn keys_that_type_or_do_something_go_to_the_page() {
        assert_eq!(page_key("a"), Some(PageKey::Text('a')));
        assert_eq!(page_key(" "), Some(PageKey::Text(' ')));
        assert_eq!(page_key("\t"), Some(PageKey::Tab));
        assert_eq!(page_key("\u{0019}"), Some(PageKey::Tab));
        assert_eq!(page_key("\n"), Some(PageKey::Enter));
        assert_eq!(page_key("\u{f72d}"), Some(PageKey::PageDown));
        for other in ["", "ab", "\u{0010}", "\u{001b}", "\u{f704}"] {
            assert_eq!(page_key(other), None, "{other:?}");
        }
    }
}
