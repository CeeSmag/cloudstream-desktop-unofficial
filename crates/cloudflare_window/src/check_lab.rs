//! The check lab (`scripts/check_lab.py`), compiled only with the feature `check-lab`: a check of the
//! helper people get beside one that differs in a single point, so that the viewer can meet the same
//! site with both. A version never makes the browser say anything else of itself.

use std::time::Duration;

use winsafe::{co, prelude::*, GetSystemMetrics, HMONITOR, RECT};

use crate::window_place::Spot;

/// Names the version; without it checks go as in the helper people get.
const VARIABLE: &str = "CS_CHECK_LAB";
/// How long `quiet` keeps a check out of sight, from its first challenge page on.
pub(crate) const UNSEEN_FOR: Duration = Duration::from_secs(6);
/// The space between the screens and a window outside them.
const GAP: i32 = 200;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Version {
    /// As in the helper people get.
    Shipped,
    /// The page starts in a window outside every screen, which then moves onto the card.
    Quiet,
    /// Pages are not asked for in dark.
    NoDark,
}

fn parse(name: &str) -> Option<Version> {
    match name {
        "" => Some(Version::Shipped),
        "quiet" => Some(Version::Quiet),
        "no-dark" => Some(Version::NoDark),
        _ => None,
    }
}

fn chosen() -> Option<Version> {
    parse(&std::env::var(VARIABLE).unwrap_or_default())
}

/// Says in the log which version this is, for the script to compare with the one it asked for. False
/// when it was asked for one it does not know.
pub(crate) fn announce() -> bool {
    let version = chosen();
    match version {
        Some(version) => tracing::info!("check lab: {version:?}"),
        None => tracing::error!("the check lab does not know this version"),
    }
    version.is_some()
}

pub(crate) fn starts_unseen() -> bool {
    chosen() == Some(Version::Quiet)
}

pub(crate) fn asks_for_dark() -> bool {
    chosen() != Some(Version::NoDark)
}

/// A place outside every screen, but next to the one the app is on: the page keeps its sharpness and
/// size when it comes on the card at `on_card`.
pub(crate) fn unseen_spot(on_card: Spot) -> Spot {
    let left = GetSystemMetrics(co::SM::XVIRTUALSCREEN);
    let top = GetSystemMetrics(co::SM::YVIRTUALSCREEN);
    let right = left.saturating_add(GetSystemMetrics(co::SM::CXVIRTUALSCREEN));
    let bottom = top.saturating_add(GetSystemMetrics(co::SM::CYVIRTUALSCREEN));
    let spots = spots_around(on_card, (left, top, right, bottom));
    let near = spots.iter().find(|spot| is_same_screen(**spot, on_card));
    near.or(spots.first()).copied().unwrap_or(on_card)
}

/// The places below, above, right and left of all screens that are next to `card`.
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

/// True when Windows counts both places to the same screen: the one they are on or closest to.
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_known_versions_are_taken() {
        assert_eq!(parse(""), Some(Version::Shipped));
        assert_eq!(parse("quiet"), Some(Version::Quiet));
        assert_eq!(parse("no-dark"), Some(Version::NoDark));
        assert_eq!(parse("quieter"), None);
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
