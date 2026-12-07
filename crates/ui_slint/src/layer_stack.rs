//! Pure typed 4-layer sliding-window (`N + N-1`) UI residency state machine.
//!
//! Models the nested ownership hierarchy:
//! - Layer 1: UI Shell (always resident in RAM)
//! - Layer 2: Main-pages (`Home`, `Browse`, `Search`, `Library`, `Settings`; max 1 active tab in
//!   RAM, all other tabs suspended in `page_cache` or SQLite)
//! - Layer 3: Details-page (ephemeral RAM + ephemeral disk cache; purged on exit)
//! - Layer 4: Video-player (ephemeral RAM + `libmpv` + `sources/`/`subtitles/`; purged on exit)
//!
//! Sliding 2-layer residency (`N + N-1`):
//! - On Layer 2 (`Main`): active tab is `Full` in RAM; other tabs are `Suspended` on disk.
//! - On Layer 3 (`Details`): Details is active in RAM; underlying Layer 2 (`N-1`) stays warm in
//!   RAM (`Full` when entered from Layer 2, or `DataOnly` via async preload after exiting Layer 4).
//! - On Layer 4 (`Player` from Details): for normal video titles, Layer 2 (`N-2`) is `Suspended`
//!   to `page_cache` (0 RAM); for trailers (`PlaybackKind::Trailer`) opened over `Home`, `Home`
//!   stays warm in RAM (`DataOnly`, never written to `page_cache`) while decoded pixels drop to 0
//!   for `libmpv`; Layer 3 (`N-1`) keeps metadata warm in RAM.
//! - On Layer 4 (`Player` from Live TV, skipping Layer 3): Layer 2 (`N-1` LiveGuide) keeps
//!   metadata warm (`DataOnly`) while decoded channel logos drop to 0 for `libmpv`.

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

/// The foreground layer currently visible to the viewer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ActiveLayer {
    /// Layer 2: one Main-page is foreground; all other Main-pages are disk-cached only.
    Main(MainTab),
    /// Layer 3: Details-page is foreground; underlying Main-page (`N-1`) stays warm in RAM.
    Details { under: MainTab },
    /// Layer 4: Video-player is foreground; `N-2` is suspended to disk, `N-1` holds data only.
    Player { under: PlayerOrigin },
}

impl Default for ActiveLayer {
    fn default() -> Self {
        Self::Main(MainTab::Home)
    }
}

/// RAM residency state of Layer 2 (at most one Main-page tab ever resides in RAM).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum Layer2Residency {
    /// No Layer 2 tab holds RAM; all tabs live on disk (`page_cache` or SQLite).
    #[default]
    Suspended,
    /// `tab`'s `Session` vectors and Slint models are in RAM; decoded pixels are 0.
    DataOnly(MainTab),
    /// `tab`'s `Session` vectors, Slint models, and visible viewport pixels are in RAM.
    Full(MainTab),
}

impl Layer2Residency {
    /// The tab currently holding Layer 2 RAM, if any.
    pub(crate) fn resident_tab(self) -> Option<MainTab> {
        match self {
            Self::Suspended => None,
            Self::DataOnly(tab) | Self::Full(tab) => Some(tab),
        }
    }

    /// True when `tab` currently holds any Layer 2 RAM (`DataOnly` or `Full`).
    pub(crate) fn holds(self, tab: MainTab) -> bool {
        self.resident_tab() == Some(tab)
    }

    /// Downgrades `Full(tab)` to `DataOnly(tab)` while keeping `DataOnly` and `Suspended` intact
    /// so empty suspended RAM is never falsely marked resident.
    pub(crate) fn downgrade_to_data_only(self, tab: MainTab) -> Self {
        match self {
            Self::Full(resident) | Self::DataOnly(resident) if resident == tab => {
                Self::DataOnly(tab)
            }
            other => other,
        }
    }
}

/// What entering Layer 4 (Video-player) should do to Layer 2 (`under`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Layer4EnterAction {
    /// Normal VOD (`3 -> 4`): Layer 2 is `N-2`, so suspend it to `page_cache` and drop its RAM.
    SuspendLayer2(MainTab),
    /// Keep Layer 2 metadata warm in RAM (`DataOnly`, never suspended to `page_cache`) while
    /// still releasing decoded pixels for `libmpv` — used for Live TV (`2 -> 4`) and trailers
    /// opened from Details over Home (`3 -> 4`, `PlaybackKind::Trailer`).
    KeepLayer2DataOnly(MainTab),
}

/// What exiting Layer 3 (`3 -> 2`) should do to restore the underlying Layer 2 tab.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Layer3ExitAction {
    /// Layer 2 stayed `Full` in RAM (`2 -> 3 -> 2`): refresh SQLite strips and reuse pixels.
    ReuseWarmFull(MainTab),
    /// Layer 2 was preloaded `DataOnly` (`4 -> 3 -> 2`): refresh SQLite and hydrate visible pixels.
    HydrateDataOnly(MainTab),
    /// Layer 2 is `Suspended` or holds a different tab: restore synchronously from `page_cache`.
    RestoreFromCache(MainTab),
}

/// What a tab switch (`from -> to`) should do to Layer 2 residency.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct TabSwitchPlan {
    pub(crate) suspend: Option<MainTab>,
    pub(crate) restore: Option<Layer3ExitAction>,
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

/// Plans Layer 2 action when entering Layer 4 (Video-player).
pub(crate) fn plan_layer4_enter(
    details_open: bool,
    current_tab: MainTab,
    is_trailer: bool,
) -> Layer4EnterAction {
    if !details_open {
        return Layer4EnterAction::KeepLayer2DataOnly(MainTab::Home);
    }
    if is_trailer && current_tab == MainTab::Home {
        return Layer4EnterAction::KeepLayer2DataOnly(MainTab::Home);
    }
    Layer4EnterAction::SuspendLayer2(current_tab)
}

/// Plans Layer 2 restoration when exiting Layer 3 (`3 -> 2`) back to `target`.
pub(crate) fn plan_layer3_exit(residency: Layer2Residency, target: MainTab) -> Layer3ExitAction {
    match residency {
        Layer2Residency::Full(tab) if tab == target => Layer3ExitAction::ReuseWarmFull(target),
        Layer2Residency::DataOnly(tab) if tab == target => {
            Layer3ExitAction::HydrateDataOnly(target)
        }
        _ => Layer3ExitAction::RestoreFromCache(target),
    }
}

/// Plans Layer 2 suspend/restore for switching from `from` to `to` (including from Details).
pub(crate) fn plan_tab_switch(
    residency: Layer2Residency,
    from: MainTab,
    to: MainTab,
    was_details: bool,
) -> TabSwitchPlan {
    if from == to {
        let restore = was_details.then(|| plan_layer3_exit(residency, to));
        return TabSwitchPlan {
            suspend: None,
            restore,
        };
    }
    let suspend = residency.resident_tab().filter(|resident| *resident != to);
    let restore = Some(plan_layer3_exit(residency, to));
    TabSwitchPlan { suspend, restore }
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

    #[test]
    fn layer4_enter_suspends_normal_titles_and_keeps_home_for_trailers_and_live_tv() {
        assert_eq!(
            plan_layer4_enter(true, MainTab::Home, false),
            Layer4EnterAction::SuspendLayer2(MainTab::Home)
        );
        assert_eq!(
            plan_layer4_enter(true, MainTab::Search, false),
            Layer4EnterAction::SuspendLayer2(MainTab::Search)
        );
        assert_eq!(
            plan_layer4_enter(true, MainTab::Home, true),
            Layer4EnterAction::KeepLayer2DataOnly(MainTab::Home)
        );
        assert_eq!(
            plan_layer4_enter(true, MainTab::Browse, true),
            Layer4EnterAction::SuspendLayer2(MainTab::Browse)
        );
        assert_eq!(
            plan_layer4_enter(false, MainTab::Home, false),
            Layer4EnterAction::KeepLayer2DataOnly(MainTab::Home)
        );
    }

    #[test]
    fn downgrade_to_data_only_preserves_suspended_and_other_tabs() {
        assert_eq!(
            Layer2Residency::Full(MainTab::Home).downgrade_to_data_only(MainTab::Home),
            Layer2Residency::DataOnly(MainTab::Home)
        );
        assert_eq!(
            Layer2Residency::DataOnly(MainTab::Home).downgrade_to_data_only(MainTab::Home),
            Layer2Residency::DataOnly(MainTab::Home)
        );
        assert_eq!(
            Layer2Residency::Suspended.downgrade_to_data_only(MainTab::Home),
            Layer2Residency::Suspended
        );
        assert_eq!(
            Layer2Residency::Full(MainTab::Browse).downgrade_to_data_only(MainTab::Home),
            Layer2Residency::Full(MainTab::Browse)
        );
    }

    #[test]
    fn layer3_exit_reuses_full_hydrates_data_only_or_restores_suspended() {
        assert_eq!(
            plan_layer3_exit(Layer2Residency::Full(MainTab::Home), MainTab::Home),
            Layer3ExitAction::ReuseWarmFull(MainTab::Home)
        );
        assert_eq!(
            plan_layer3_exit(Layer2Residency::DataOnly(MainTab::Home), MainTab::Home),
            Layer3ExitAction::HydrateDataOnly(MainTab::Home)
        );
        assert_eq!(
            plan_layer3_exit(Layer2Residency::Suspended, MainTab::Home),
            Layer3ExitAction::RestoreFromCache(MainTab::Home)
        );
        assert_eq!(
            plan_layer3_exit(Layer2Residency::Full(MainTab::Browse), MainTab::Home),
            Layer3ExitAction::RestoreFromCache(MainTab::Home)
        );
    }

    #[test]
    fn tab_switch_suspends_warm_parent_even_when_leaving_details() {
        assert_eq!(
            plan_tab_switch(
                Layer2Residency::Full(MainTab::Home),
                MainTab::Home,
                MainTab::Browse,
                true,
            ),
            TabSwitchPlan {
                suspend: Some(MainTab::Home),
                restore: Some(Layer3ExitAction::RestoreFromCache(MainTab::Browse)),
            }
        );
        assert_eq!(
            plan_tab_switch(
                Layer2Residency::Suspended,
                MainTab::Home,
                MainTab::Browse,
                true,
            ),
            TabSwitchPlan {
                suspend: None,
                restore: Some(Layer3ExitAction::RestoreFromCache(MainTab::Browse)),
            }
        );
    }

    #[test]
    fn tab_switch_to_same_tab_reuses_warm_parent_only_when_closing_details() {
        assert_eq!(
            plan_tab_switch(
                Layer2Residency::Full(MainTab::Home),
                MainTab::Home,
                MainTab::Home,
                true,
            ),
            TabSwitchPlan {
                suspend: None,
                restore: Some(Layer3ExitAction::ReuseWarmFull(MainTab::Home)),
            }
        );
        assert_eq!(
            plan_tab_switch(
                Layer2Residency::Full(MainTab::Home),
                MainTab::Home,
                MainTab::Home,
                false,
            ),
            TabSwitchPlan {
                suspend: None,
                restore: None,
            }
        );
    }
}
