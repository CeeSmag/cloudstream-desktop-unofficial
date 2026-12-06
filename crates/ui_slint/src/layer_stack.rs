//! Pure typed 4-layer UI residency state machine.
//!
//! Models the nested ownership hierarchy:
//! - Layer 1: UI Shell (always resident in RAM)
//! - Layer 2: Main-pages (`Home`, `Browse`, `Search`, `Library`, `Settings`; max 1 active in RAM,
//!   inactive tabs suspended to `page_cache` or SQLite)
//! - Layer 3: Details-page (ephemeral RAM + ephemeral disk cache; purged on exit)
//! - Layer 4: Video-player (ephemeral RAM + `libmpv` + `sources/`/`subtitles/`; purged on exit)
//!
//! Includes the Live TV shortcut (`Layer 2 Home/LiveGuide -> Layer 4 Video-player -> Layer 2`)
//! explicitly via [`PlayerOrigin`].

/// One of the five Layer 2 Main-pages in the top bar / nav rail.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub(crate) enum MainTab {
    #[default]
    Home,
    Browse,
    Search,
    Library,
    Settings,
}

impl MainTab {
    /// Converts a Slint tab index (`0..=4`) into a typed [`MainTab`].
    pub(crate) fn from_index(tab: i32) -> Self {
        match tab {
            1 => Self::Browse,
            2 => Self::Search,
            3 => Self::Library,
            4 => Self::Settings,
            _ => Self::Home,
        }
    }

    /// The Slint tab index (`0..=4`) corresponding to this tab.
    pub(crate) fn index(self) -> i32 {
        match self {
            Self::Home => 0,
            Self::Browse => 1,
            Self::Search => 2,
            Self::Library => 3,
            Self::Settings => 4,
        }
    }
}

/// Which screen sits directly underneath Layer 4 (Video-player).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PlayerOrigin {
    /// Normal VOD playback opened from Layer 3 (Details) over a Layer 2 tab.
    Details(MainTab),
    /// Direct Live TV playback opened from Layer 2 (Home LiveGuide), skipping Layer 3.
    LiveGuide,
}

/// The single foreground layer currently allowed to hold live screen RAM.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ActiveLayer {
    /// Layer 2: one Main-page is foreground; all other Main-pages are disk-cached only.
    Main(MainTab),
    /// Layer 3: Details-page is foreground; the underlying Main-page is suspended to disk.
    Details { under: MainTab },
    /// Layer 4: Video-player is foreground; underlying layers have suspended RAM.
    Player { under: PlayerOrigin },
}

impl Default for ActiveLayer {
    fn default() -> Self {
        Self::Main(MainTab::Home)
    }
}

/// Derives the authoritative [`ActiveLayer`] from current window flags.
pub(crate) fn active_layer_of(player_open: bool, details_open: bool, tab: i32) -> ActiveLayer {
    let main = MainTab::from_index(tab);
    if player_open {
        let under = if details_open {
            PlayerOrigin::Details(main)
        } else {
            PlayerOrigin::LiveGuide
        };
        return ActiveLayer::Player { under };
    }
    if details_open {
        return ActiveLayer::Details { under: main };
    }
    ActiveLayer::Main(main)
}

/// True only when `target` is the foreground Layer 2 Main-page (no Details or Player above it).
pub(crate) fn is_main_tab_foreground(
    player_open: bool,
    details_open: bool,
    current_tab: i32,
    target: MainTab,
) -> bool {
    active_layer_of(player_open, details_open, current_tab) == ActiveLayer::Main(target)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn main_tab_round_trips_indices() {
        let cases = [
            (0, MainTab::Home),
            (1, MainTab::Browse),
            (2, MainTab::Search),
            (3, MainTab::Library),
            (4, MainTab::Settings),
        ];
        for (idx, tab) in cases {
            assert_eq!(MainTab::from_index(idx), tab);
            assert_eq!(tab.index(), idx);
        }
        assert_eq!(MainTab::from_index(-1), MainTab::Home);
        assert_eq!(MainTab::from_index(99), MainTab::Home);
    }

    #[test]
    fn active_layer_models_normal_and_live_tv_stacks() {
        assert_eq!(
            active_layer_of(false, false, 0),
            ActiveLayer::Main(MainTab::Home)
        );
        assert_eq!(
            active_layer_of(false, false, 1),
            ActiveLayer::Main(MainTab::Browse)
        );
        assert_eq!(
            active_layer_of(false, true, 1),
            ActiveLayer::Details {
                under: MainTab::Browse
            }
        );
        assert_eq!(
            active_layer_of(true, true, 2),
            ActiveLayer::Player {
                under: PlayerOrigin::Details(MainTab::Search)
            }
        );
        assert_eq!(
            active_layer_of(true, false, 0),
            ActiveLayer::Player {
                under: PlayerOrigin::LiveGuide
            }
        );
    }

    #[test]
    fn main_tab_is_foreground_only_when_no_overlay_is_above_it() {
        assert!(is_main_tab_foreground(false, false, 0, MainTab::Home));
        assert!(!is_main_tab_foreground(false, false, 0, MainTab::Browse));
        assert!(!is_main_tab_foreground(false, true, 0, MainTab::Home));
        assert!(!is_main_tab_foreground(true, false, 0, MainTab::Home));
        assert!(!is_main_tab_foreground(true, true, 0, MainTab::Home));
    }
}
