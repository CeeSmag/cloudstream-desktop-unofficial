//! Where the phone screen with a plugin's windows is in the app's window: as tall as the window and
//! in the middle of it. Pure sums; every length is in the window's logical pixels.

use core_model::{SettingsUiFrame, SettingsUiScreen};

/// The part of the screen that is drawn, in its pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct DrawnPart {
    x: u32,
    y: u32,
    width: u32,
    height: u32,
}

impl From<&SettingsUiFrame> for DrawnPart {
    fn from(frame: &SettingsUiFrame) -> Self {
        Self {
            x: frame.x,
            y: frame.y,
            width: frame.width,
            height: frame.height,
        }
    }
}

/// The app's window.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct AppWindow {
    pub(crate) width: f32,
    pub(crate) height: f32,
    /// The display's real pixels per logical pixel.
    pub(crate) scale: f32,
}

/// A rectangle in the app's window.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub(crate) struct Place {
    pub(crate) x: f32,
    pub(crate) y: f32,
    pub(crate) width: f32,
    pub(crate) height: f32,
}

/// The whole screen's place. It starts on a whole pixel of the display: text stays sharp.
pub(crate) fn screen_place(screen: SettingsUiScreen, window: AppWindow) -> Place {
    let unit = unit_of(screen);
    let (width, height) = (screen.width as f32 * unit, screen.height as f32 * unit);
    let display = window.scale.max(f32::MIN_POSITIVE);
    let middle = |room: f32, own: f32| ((room - own) / 2.0 * display).round() / display;
    Place {
        x: middle(window.width, width),
        y: middle(window.height, height),
        width,
        height,
    }
}

/// The place of the part of the screen that is drawn.
pub(crate) fn part_place(part: DrawnPart, screen: SettingsUiScreen, at: Place) -> Place {
    let unit = unit_of(screen);
    Place {
        x: at.x + part.x as f32 * unit,
        y: at.y + part.y as f32 * unit,
        width: part.width as f32 * unit,
        height: part.height as f32 * unit,
    }
}

/// Whether a point of the window is on the screen.
pub(crate) fn is_on_screen(at: Place, x: f32, y: f32) -> bool {
    (at.x..at.x + at.width).contains(&x) && (at.y..at.y + at.height).contains(&y)
}

/// A point of the window as the screen sees it; beside the screen, the nearest point of its edge
/// (where a drag that left the screen is).
pub(crate) fn point_on_screen(at: Place, x: f32, y: f32) -> (f32, f32) {
    let inside = |value: f32, size: f32| value.clamp(0.0, (size - 1.0).max(0.0));
    (inside(x - at.x, at.width), inside(y - at.y, at.height))
}

/// Logical pixels per pixel of the screen.
fn unit_of(screen: SettingsUiScreen) -> f32 {
    if screen.scale > 0.0 {
        1.0 / screen.scale
    } else {
        1.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WINDOW: AppWindow = AppWindow {
        width: 1000.0,
        height: 700.0,
        scale: 1.5,
    };
    const SCREEN: SettingsUiScreen = SettingsUiScreen {
        width: 600,
        height: 1050,
        scale: 1.5,
        backdrop: 0.6,
    };

    #[test]
    fn the_screen_is_in_the_middle_and_as_tall_as_the_window() {
        let place = screen_place(SCREEN, WINDOW);
        let expected = Place {
            x: 300.0,
            y: 0.0,
            width: 400.0,
            height: 700.0,
        };
        assert_eq!(place, expected);
    }

    #[test]
    fn the_screen_starts_on_a_whole_pixel_of_the_display() {
        let odd = SettingsUiScreen {
            width: 601,
            ..SCREEN
        };
        let x = screen_place(odd, WINDOW).x * WINDOW.scale;
        assert!((x - x.round()).abs() < 0.001, "{x}");
    }

    #[test]
    fn a_part_of_the_screen_keeps_its_place_on_it() {
        let frame = SettingsUiFrame {
            x: 30,
            y: 90,
            width: 300,
            height: 150,
            rgba: Vec::new(),
        };
        let place = part_place(
            DrawnPart::from(&frame),
            SCREEN,
            screen_place(SCREEN, WINDOW),
        );
        let expected = Place {
            x: 320.0,
            y: 60.0,
            width: 200.0,
            height: 100.0,
        };
        assert_eq!(place, expected);
    }

    #[test]
    fn clicks_land_on_the_screen_and_beside_it_on_its_edge() {
        let at = screen_place(SCREEN, WINDOW);
        assert!(is_on_screen(at, 300.0, 0.0) && is_on_screen(at, 699.0, 699.0));
        assert!(!is_on_screen(at, 299.0, 50.0) && !is_on_screen(at, 700.0, 50.0));
        assert!(!is_on_screen(Place::default(), 0.0, 0.0));
        assert_eq!(point_on_screen(at, 310.0, 50.0), (10.0, 50.0));
        assert_eq!(point_on_screen(at, 5.0, 50.0), (0.0, 50.0));
        assert_eq!(point_on_screen(at, 990.0, 5000.0), (399.0, 699.0));
        assert_eq!(point_on_screen(Place::default(), 7.0, 7.0), (0.0, 0.0));
    }

    #[test]
    fn a_screen_without_a_size_takes_no_room() {
        let place = screen_place(SettingsUiScreen::default(), WINDOW);
        assert_eq!((place.width, place.height), (0.0, 0.0));
        assert!(place.x.is_finite() && place.y.is_finite());
    }
}
