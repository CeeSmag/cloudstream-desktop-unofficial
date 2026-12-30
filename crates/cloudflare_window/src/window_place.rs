//! Where a check's window is: on the card in the app's window.

use cloudflare_bridge::CardPlacement;
use tao::window::Window;

/// Left, top, width and height of a window.
#[cfg(any(windows, test))]
pub(crate) type Spot = (i32, i32, u32, u32);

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

/// Keeps a window on the card.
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

    /// The version `quiet` of the check lab: just outside every screen.
    #[cfg(feature = "check-lab")]
    pub(crate) fn put_out_of_sight(&mut self, window: &Window, card: &CardPlacement) {
        let corner = crate::windows_presentation::client_corner(card.owner).unwrap_or_default();
        self.move_to(
            window,
            crate::check_lab::unseen_spot(card_spot(corner, card)),
        );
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
}
