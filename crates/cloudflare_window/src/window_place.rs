//! Where a check's window is: on the card, or just outside every screen. A browser runs a page it
//! does not show at almost a standstill, so a check nobody has to look at yet runs in a window
//! that is open but lies where no screen is.

use cloudflare_bridge::CardPlacement;
use tao::window::Window;

/// The space between the screens and a window outside them.
#[cfg(any(windows, test))]
const GAP: i32 = 200;

/// Left, top, width and height of a window.
#[cfg(any(windows, test))]
pub(crate) type Spot = (i32, i32, u32, u32);

/// Left, top, right and bottom of the smallest box around all screens.
#[cfg(any(windows, test))]
pub(crate) type Screens = (i32, i32, i32, i32);

/// The place of a card that hangs from the bottom right `corner` of the app's window.
#[cfg(any(windows, test))]
fn card_spot(corner: (i32, i32), card: &CardPlacement) -> Spot {
    let from = |edge: i32, gap: u32, side: u32| {
        edge.saturating_sub_unsigned(gap)
            .saturating_sub_unsigned(side)
    };
    (
        from(corner.0, card.right, card.width),
        from(corner.1, card.bottom, card.height),
        card.width,
        card.height,
    )
}

/// The places below, above, right and left of all screens that are next to `card`.
#[cfg(any(windows, test))]
pub(crate) fn unseen_spots(card: Spot, screens: Screens) -> [Spot; 4] {
    let (x, y, width, height) = card;
    let (left, top, right, bottom) = screens;
    let before = |edge: i32, side: u32| edge.saturating_sub(GAP).saturating_sub_unsigned(side);
    [
        (x, bottom.saturating_add(GAP), width, height),
        (x, before(top, height), width, height),
        (right.saturating_add(GAP), y, width, height),
        (before(left, width), y, width, height),
    ]
}

/// Moves a window between the card and its place out of sight.
#[cfg(windows)]
#[derive(Default)]
pub(crate) struct WindowPlace {
    spot: Option<Spot>,
}

#[cfg(windows)]
impl WindowPlace {
    /// False while the app's window is minimised or gone.
    pub(crate) fn has_room(card: &CardPlacement) -> bool {
        crate::windows_presentation::client_corner(card.owner).is_some()
    }

    /// On the card. None when the app's window is minimised or gone; else whether the window had to
    /// move.
    pub(crate) fn put_on_card(&mut self, window: &Window, card: &CardPlacement) -> Option<bool> {
        let corner = crate::windows_presentation::client_corner(card.owner)?;
        Some(self.move_to(window, card_spot(corner, card)))
    }

    /// Outside every screen, but next to the one the app is on: the page keeps its sharpness and
    /// size when it comes on the card.
    pub(crate) fn put_out_of_sight(&mut self, window: &Window, card: &CardPlacement) {
        use crate::windows_presentation::{client_corner, is_same_screen, screens};
        let on_card = card_spot(client_corner(card.owner).unwrap_or_default(), card);
        let spots = unseen_spots(on_card, screens());
        let near = spots.iter().find(|spot| is_same_screen(**spot, on_card));
        if let Some(spot) = near.or(spots.first()) {
            self.move_to(window, *spot);
        }
    }

    fn move_to(&mut self, window: &Window, spot: Spot) -> bool {
        let is_elsewhere = self.spot.replace(spot) != Some(spot);
        if is_elsewhere {
            window.set_inner_size(tao::dpi::PhysicalSize::new(spot.2, spot.3));
            window.set_outer_position(tao::dpi::PhysicalPosition::new(spot.0, spot.1));
        }
        is_elsewhere
    }
}

/// No other system lets a program place its windows, so checks have ordinary windows there.
#[cfg(not(windows))]
#[derive(Default)]
pub(crate) struct WindowPlace {}

#[cfg(not(windows))]
impl WindowPlace {
    pub(crate) fn has_room(_card: &CardPlacement) -> bool {
        false
    }

    pub(crate) fn put_on_card(&mut self, _window: &Window, _card: &CardPlacement) -> Option<bool> {
        None
    }

    pub(crate) fn put_out_of_sight(&mut self, _window: &Window, _card: &CardPlacement) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_card_hangs_from_the_bottom_right_corner() {
        let card = CardPlacement {
            visible: true,
            owner: 1,
            right: 20,
            bottom: 30,
            width: 400,
            height: 300,
        };
        assert_eq!(card_spot((1920, 1080), &card), (1500, 750, 400, 300));
        assert_eq!(card_spot((-100, 200), &card), (-520, -130, 400, 300));
    }

    #[test]
    fn no_unseen_place_touches_a_screen() {
        for screens in [(0, 0, 2560, 1440), (-1920, -300, 2560, 1440)] {
            for card in [(2000, 1000, 420, 330), (-1500, 100, 700, 600)] {
                for (left, top, width, height) in unseen_spots(card, screens) {
                    let right = left.saturating_add_unsigned(width);
                    let bottom = top.saturating_add_unsigned(height);
                    let is_outside = right < screens.0
                        || bottom < screens.1
                        || left > screens.2
                        || top > screens.3;
                    assert!(is_outside, "{left},{top} in {screens:?}");
                }
            }
        }
    }
}
