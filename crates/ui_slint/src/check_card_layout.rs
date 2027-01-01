//! Where the check card sits in the window and how large the check on it is (pure).

use cloudflare_bridge::{CardHost, CardPlacement};

/// Space between the card and the right edge of the window.
pub(crate) const MARGIN: f32 = 24.0;
/// Space between the card and the bottom edge of the window.
const BOTTOM_GAP: f32 = 24.0;
/// The same while a video plays, so the card stays clear of the player's controls.
const PLAYER_BOTTOM_GAP: f32 = 152.0;
/// The card's frame around the check.
pub(crate) const INSET: f32 = 8.0;
/// The line with the site's name and the buttons.
pub(crate) const HEADER: f32 = 48.0;
/// Room kept free above the card (the top bar).
const TOP_ROOM: f32 = 68.0;

/// Large enough for Cloudflare's box below its longest text and a site's name on two lines. Nobody
/// scrolls the page to the box but the viewer. `scripts/check_verify_card.py` tries it with such a page.
const USUAL: (f32, f32) = (420.0, 400.0);
/// For a site whose check does not fit.
const LARGER: (f32, f32) = (900.0, 640.0);
/// A window too small for the card gets one of this size anyway.
const SMALLEST: (f32, f32) = (300.0, 200.0);

/// What decides the card's shape.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct CardRoom {
    /// The window's size in logical pixels.
    pub(crate) window: (f32, f32),
    pub(crate) in_player: bool,
    pub(crate) larger: bool,
}

/// The check inside the card, in logical pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct CardLayout {
    pub(crate) width: f32,
    pub(crate) height: f32,
    pub(crate) bottom_gap: f32,
}

impl CardLayout {
    pub(crate) fn fit(room: CardRoom) -> Self {
        let bottom_gap = if room.in_player {
            PLAYER_BOTTOM_GAP
        } else {
            BOTTOM_GAP
        };
        let wanted = if room.larger { LARGER } else { USUAL };
        let free_width = room.window.0 - 2.0 * (MARGIN + INSET);
        let free_height = room.window.1 - bottom_gap - INSET - HEADER - TOP_ROOM;
        Self {
            width: wanted.0.min(free_width).max(SMALLEST.0),
            height: wanted.1.min(free_height).max(SMALLEST.1),
            bottom_gap,
        }
    }

    /// The same for the helper, in the screen's own pixels.
    pub(crate) fn placement(&self, visible: bool, host: CardHost, scale: f32) -> CardPlacement {
        CardPlacement {
            visible,
            host,
            right: to_pixels(MARGIN + INSET, scale),
            bottom: to_pixels(self.bottom_gap + INSET, scale),
            width: to_pixels(self.width, scale),
            height: to_pixels(self.height, scale),
        }
    }
}

#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // bounded just before the cast
fn to_pixels(length: f32, scale: f32) -> u32 {
    (length * scale).round().clamp(1.0, 10_000.0) as u32
}

#[cfg(test)]
mod tests {
    use super::*;

    const ROOM: CardRoom = CardRoom {
        window: (1_920.0, 1_080.0),
        in_player: false,
        larger: false,
    };

    #[test]
    fn the_card_has_its_usual_or_its_larger_size() {
        let usual = CardLayout::fit(ROOM);
        assert_eq!((usual.width, usual.height), USUAL);
        let larger = CardLayout::fit(CardRoom {
            larger: true,
            ..ROOM
        });
        assert_eq!((larger.width, larger.height), LARGER);
    }

    #[test]
    fn a_small_window_gets_a_card_that_fits() {
        let room = CardRoom {
            window: (760.0, 560.0),
            larger: true,
            ..ROOM
        };
        let card = CardLayout::fit(room);
        assert!(card.width + 2.0 * (MARGIN + INSET) <= 760.0);
        assert!(card.height + card.bottom_gap + INSET + HEADER <= 560.0);
        let tiny = CardLayout::fit(CardRoom {
            window: (10.0, 10.0),
            ..ROOM
        });
        assert_eq!((tiny.width, tiny.height), SMALLEST);
    }

    #[test]
    fn the_card_stays_clear_of_the_players_controls() {
        let player = CardLayout::fit(CardRoom {
            in_player: true,
            ..ROOM
        });
        assert!(player.bottom_gap > CardLayout::fit(ROOM).bottom_gap + 90.0);
    }

    #[test]
    fn the_helper_hears_the_place_in_screen_pixels() {
        let card = CardLayout::fit(ROOM).placement(true, CardHost::AppWindow(7), 1.5);
        assert_eq!(
            card,
            CardPlacement {
                visible: true,
                host: CardHost::AppWindow(7),
                right: 48,
                bottom: 48,
                width: 630,
                height: 600,
            }
        );
        assert_eq!(to_pixels(0.0, 1.0), 1);
        assert_eq!(to_pixels(1_000_000.0, 1.0), 10_000);
    }
}
