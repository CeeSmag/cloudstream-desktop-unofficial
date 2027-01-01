//! Where a check's window is: on the card in the app's window, or outside every screen while its page
//! runs without the viewer.

#[cfg(any(windows, target_os = "linux", test))]
use cloudflare_bridge::CardHost;
use cloudflare_bridge::CardPlacement;
#[cfg(windows)]
use winsafe::{co, prelude::*, GetSystemMetrics, HMONITOR, RECT};

use crate::check_window::CheckWindow;

/// Left, top, width and height of a window.
#[cfg(any(windows, test))]
type Spot = (i32, i32, u32, u32);

/// The space between the screens and a window outside them.
#[cfg(any(windows, test))]
const GAP: i32 = 200;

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

/// The places below, above, right and left of all `screens` (left, top, right, bottom) that are next to
/// `card`.
#[cfg(any(windows, test))]
fn spots_around(card: Spot, screens: (i32, i32, i32, i32)) -> [Spot; 4] {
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

/// A place outside every screen, but next to the one the app is on: the page keeps its sharpness and
/// size when it comes on the card at `on_card`.
#[cfg(windows)]
fn unseen_spot(on_card: Spot) -> Spot {
    let left = GetSystemMetrics(co::SM::XVIRTUALSCREEN);
    let top = GetSystemMetrics(co::SM::YVIRTUALSCREEN);
    let right = left.saturating_add(GetSystemMetrics(co::SM::CXVIRTUALSCREEN));
    let bottom = top.saturating_add(GetSystemMetrics(co::SM::CYVIRTUALSCREEN));
    let spots = spots_around(on_card, (left, top, right, bottom));
    let near = spots.iter().find(|spot| is_same_screen(**spot, on_card));
    near.or(spots.first()).copied().unwrap_or(on_card)
}

/// True when Windows counts both places to the same screen: the one they are on or closest to.
#[cfg(windows)]
fn is_same_screen(one: Spot, other: Spot) -> bool {
    let screen = |(left, top, width, height): Spot| {
        let area = RECT {
            left,
            top,
            right: left.saturating_add_unsigned(width),
            bottom: top.saturating_add_unsigned(height),
        };
        HMONITOR::MonitorFromRect(area, co::MONITOR::DEFAULTTONEAREST)
    };
    screen(one) == screen(other)
}

/// Keeps a window where it belongs.
#[cfg(windows)]
#[derive(Default)]
pub(crate) struct WindowPlace {
    spot: Option<Spot>,
}

#[cfg(windows)]
impl WindowPlace {
    pub(crate) fn is_part_of_app(card: &CardPlacement) -> bool {
        matches!(card.host, CardHost::AppWindow(_))
    }

    /// False while the app's window is minimised or gone.
    pub(crate) fn has_room(card: &CardPlacement) -> bool {
        Self::app_corner(card).is_some()
    }

    /// The bottom right corner of the app's window.
    fn app_corner(card: &CardPlacement) -> Option<(i32, i32)> {
        let CardHost::AppWindow(handle) = card.host else {
            return None;
        };
        crate::windows_presentation::client_corner(handle)
    }

    /// On the card. None when the app's window is minimised or gone; else whether the window had to
    /// move.
    pub(crate) fn put_on_card(
        &mut self,
        window: &CheckWindow,
        card: &CardPlacement,
    ) -> Option<bool> {
        let corner = Self::app_corner(card)?;
        Some(self.move_to(window, card_spot(corner, card)))
    }

    /// Just outside every screen. While the app is minimised it stays where it is.
    pub(crate) fn put_out_of_sight(&mut self, window: &CheckWindow, card: &CardPlacement) {
        let corner = Self::app_corner(card);
        if corner.is_some() || self.spot.is_none() {
            let on_card = card_spot(corner.unwrap_or_default(), card);
            self.move_to(window, unseen_spot(on_card));
        }
    }

    fn move_to(&mut self, window: &CheckWindow, spot: Spot) -> bool {
        let is_elsewhere = self.spot.replace(spot) != Some(spot);
        if is_elsewhere {
            window.set_inner_size(tao::dpi::PhysicalSize::new(spot.2, spot.3));
            window.set_outer_position(tao::dpi::PhysicalPosition::new(spot.0, spot.1));
        }
        is_elsewhere
    }
}

/// No other system lets a program place its windows. On Linux the app draws the page in its card itself,
/// from the pictures `picture_window` sends; anywhere else, and where the app does not draw it, a check
/// has an ordinary window, which the viewer sees from the start.
#[cfg(not(windows))]
#[derive(Default)]
pub(crate) struct WindowPlace {}

#[cfg(target_os = "linux")]
impl WindowPlace {
    pub(crate) fn is_part_of_app(card: &CardPlacement) -> bool {
        matches!(card.host, CardHost::Picture { .. })
    }

    /// The app closes the card when it cannot show it.
    pub(crate) fn has_room(_card: &CardPlacement) -> bool {
        true
    }

    /// The app moves what it draws by itself, so the window never has to.
    pub(crate) fn put_on_card(
        &mut self,
        window: &CheckWindow,
        card: &CardPlacement,
    ) -> Option<bool> {
        let CheckWindow::Picture(picture) = window else {
            return None;
        };
        picture.put_on_card(card);
        Some(false)
    }

    pub(crate) fn put_out_of_sight(&mut self, window: &CheckWindow, card: &CardPlacement) {
        if let CheckWindow::Picture(picture) = window {
            picture.put_out_of_sight(card);
        }
    }
}

#[cfg(not(any(windows, target_os = "linux")))]
impl WindowPlace {
    pub(crate) fn is_part_of_app(_card: &CardPlacement) -> bool {
        false
    }

    pub(crate) fn has_room(_card: &CardPlacement) -> bool {
        false
    }

    pub(crate) fn put_on_card(
        &mut self,
        _window: &CheckWindow,
        _card: &CardPlacement,
    ) -> Option<bool> {
        None
    }

    pub(crate) fn put_out_of_sight(&mut self, _window: &CheckWindow, _card: &CardPlacement) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_card_hangs_from_the_bottom_right_corner() {
        let card = CardPlacement {
            visible: true,
            host: CardHost::AppWindow(1),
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
                for (left, top, width, height) in spots_around(card, screens) {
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
