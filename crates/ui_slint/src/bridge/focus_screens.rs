//! The rows each screen offers to the remote, and what its title-page buttons are.

use slint::{ComponentHandle, Model};

use crate::episode_groups::episode_columns_for_width;
use crate::episode_pickers::EpisodePickers;
use crate::focus_grid::grid_rows;
use crate::{
    CloudStream, DubChoice, HomeExpanded, HomeLayout, HomePreview, SkipAheadSources,
    TitlePageExtras,
};

/// The screens with their own focus.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum FocusScreen {
    Home,
    Browse,
    Search,
    Library,
    Settings,
    Details,
}

/// Left nav rail inset + right page padding + grid padding + scroll bar, in logical pixels.
const GRID_CHROME: f32 = 80.0 + 36.0 + 16.0 + 14.0;
/// One tile and its gap.
const TILE_STEP: f32 = 172.0;
/// Below this the top bar drops the long logo and the provider chip.
const NARROW_WIDTH: f32 = 980.0;
/// Above this the top bar also shows how the opening goes.
const WIDE_WIDTH: f32 = 1200.0;

/// The screen the keys act on; None while the player is open (it has its own keys).
pub(crate) fn current_screen(ui: &CloudStream) -> Option<FocusScreen> {
    if ui.get_player_open() || ui.get_starting() {
        return None;
    }
    if !ui.get_details_title().is_empty() {
        return Some(FocusScreen::Details);
    }
    Some(match ui.get_tab() {
        0 => FocusScreen::Home,
        1 => FocusScreen::Browse,
        2 => FocusScreen::Search,
        3 => FocusScreen::Library,
        _ => FocusScreen::Settings,
    })
}

/// The window's width in logical pixels.
pub(crate) fn logical_width(ui: &CloudStream) -> f32 {
    let window = ui.window();
    window.size().width as f32 / window.scale_factor().max(0.5)
}

/// Follows the window's width: grid columns, episode card columns, and top-bar width class.
/// Returns whether a grid has another number of columns now.
pub(crate) fn follow_window_width(ui: &CloudStream) -> bool {
    let width = logical_width(ui);
    let columns = columns_for_width(width);
    let ep_columns = episode_columns_for_width(width);
    let changed = ui.get_grid_columns() != columns || ui.get_episode_columns() != ep_columns;
    if changed {
        ui.set_grid_columns(columns);
        ui.set_episode_columns(ep_columns);
    }
    ui.set_narrow_window(width < NARROW_WIDTH);
    ui.set_wide_window(width > WIDE_WIDTH);
    changed
}

pub(crate) fn columns_for_width(logical_width: f32) -> i32 {
    (((logical_width - GRID_CHROME + 12.0) / TILE_STEP).floor() as i32).max(1)
}

/// The item counts of `screen`'s rows (Home also tells the window where its rows are).
pub(crate) fn screen_rows(ui: &CloudStream, screen: FocusScreen) -> Vec<usize> {
    let columns = usize::try_from(ui.get_grid_columns()).unwrap_or(1);
    match screen {
        FocusScreen::Home => home_rows(ui, columns),
        FocusScreen::Browse => grid_rows(ui.get_browse_items().row_count(), columns),
        FocusScreen::Library => grid_rows(ui.get_library_items().row_count(), columns),
        FocusScreen::Search => {
            let mut rows = vec![1];
            rows.extend(grid_rows(ui.get_search_items().row_count(), columns));
            rows
        }
        FocusScreen::Settings => Vec::new(),
        FocusScreen::Details => details_rows(ui),
    }
}

fn home_rows(ui: &CloudStream, columns: usize) -> Vec<usize> {
    if ui.get_home_layout() == HomeLayout::LiveGuide {
        // The guide is one row for the grid; its own keys move inside it (`live_guide_focus`).
        ui.set_hero_row(-1);
        ui.set_continue_row(-1);
        ui.set_shelf_row_base(0);
        return vec![1];
    }
    let mut rows = Vec::new();
    let continue_count = ui.get_continue_items().row_count();
    let has_hero = ui.global::<HomePreview>().get_has_item();
    ui.set_hero_row(if has_hero { 0 } else { -1 });
    if has_hero {
        rows.push(1);
    }
    if continue_count > 0 {
        ui.set_continue_row(i32::try_from(rows.len()).unwrap_or(0));
        rows.push(continue_count);
    } else {
        ui.set_continue_row(-1);
    }
    ui.set_shelf_row_base(i32::try_from(rows.len()).unwrap_or(0));
    let expanded = ui.global::<HomeExpanded>();
    let expanded_idx = usize::try_from(expanded.get_shelf_index()).ok();
    for (index, shelf) in ui.get_home_shelves().iter().enumerate() {
        if expanded_idx == Some(index) {
            rows.extend(grid_rows(expanded.get_items().row_count(), columns));
            break;
        }
        rows.push(shelf.items.row_count());
    }
    rows
}

/// The title page's picker row (Dub / Sub pills, then season pills) as the UI shows it.
pub(crate) fn episode_pickers(ui: &CloudStream) -> EpisodePickers {
    EpisodePickers::new(
        ui.global::<DubChoice>().get_labels().row_count(),
        ui.get_season_labels().row_count(),
    )
}

fn details_rows(ui: &CloudStream) -> Vec<usize> {
    let buttons = DetailsButtons::of(ui);
    let mut rows = vec![buttons.count()];
    let pickers = episode_pickers(ui);
    if pickers.len() > 0 {
        rows.push(pickers.len());
    }
    let cols = usize::try_from(ui.get_episode_columns())
        .unwrap_or(1)
        .max(1);
    if !ui.global::<TitlePageExtras>().get_coming_soon() {
        rows.extend(grid_rows(ui.get_episodes().row_count(), cols));
    }
    let recommended = ui
        .global::<TitlePageExtras>()
        .get_recommendations()
        .row_count();
    if recommended > 0 {
        rows.push(recommended);
    }
    rows
}

/// How many focus rows the title page's episode grid takes (none for an announced title).
pub(crate) fn episode_grid_rows(ui: &CloudStream) -> usize {
    if ui.global::<TitlePageExtras>().get_coming_soon() {
        return 0;
    }
    let cols = usize::try_from(ui.get_episode_columns())
        .unwrap_or(1)
        .max(1);
    grid_rows(ui.get_episodes().row_count(), cols).len()
}

/// A button of the title page's first row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum DetailsAction {
    Play,
    Resume,
    Bookmark,
    Trailer,
    Back,
    PlayNow,
    /// The notice that sources that can't skip ahead are off (opens the setting).
    SkipAheadSetting,
}

/// Which buttons the title page shows (the same rules as `details.slint`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct DetailsButtons {
    pub(crate) loading: bool,
    pub(crate) has_resume: bool,
    pub(crate) show_secondary_play: bool,
    pub(crate) opening: bool,
    /// Announced, not playable yet: no Resume or Play.
    pub(crate) coming_soon: bool,
    pub(crate) has_trailer: bool,
    /// Sources that can't skip ahead are turned off: the opening card shows its notice.
    pub(crate) skip_ahead_off: bool,
}

impl DetailsButtons {
    pub(crate) fn of(ui: &CloudStream) -> Self {
        Self {
            loading: ui.get_details_loading(),
            has_resume: !ui.get_resume_label().is_empty(),
            show_secondary_play: ui.get_show_secondary_play(),
            opening: ui.get_open_busy(),
            coming_soon: ui.global::<TitlePageExtras>().get_coming_soon(),
            has_trailer: ui.global::<TitlePageExtras>().get_has_trailer(),
            skip_ahead_off: !ui.global::<SkipAheadSources>().get_allowed(),
        }
    }

    /// The buttons in their order on screen.
    pub(crate) fn order(self) -> Vec<DetailsAction> {
        if self.loading {
            return vec![DetailsAction::Back];
        }
        let mut order = Vec::new();
        let has_resume = self.has_resume && !self.coming_soon;
        if has_resume {
            order.push(DetailsAction::Resume);
        }
        if !self.coming_soon && (!has_resume || self.show_secondary_play) {
            order.push(DetailsAction::Play);
        }
        order.push(DetailsAction::Bookmark);
        if self.has_trailer {
            order.push(DetailsAction::Trailer);
        }
        order.push(DetailsAction::Back);
        if self.opening {
            order.push(DetailsAction::PlayNow);
            if self.skip_ahead_off {
                order.push(DetailsAction::SkipAheadSetting);
            }
        }
        order
    }

    pub(crate) fn count(self) -> usize {
        self.order().len()
    }

    /// Where the button that was at `col` of `before` is now. The first button is the one that
    /// goes on watching (Resume, else Play): it stays the first, whatever it is called now, and
    /// takes over from a button that is gone.
    pub(crate) fn place_of(self, before: Self, col: i32) -> i32 {
        let action = usize::try_from(col)
            .ok()
            .filter(|place| *place > 0)
            .and_then(|place| before.order().get(place).copied());
        action
            .and_then(|action| self.order().iter().position(|button| *button == action))
            .and_then(|place| i32::try_from(place).ok())
            .unwrap_or(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn details_buttons_order_matches_the_page() {
        let buttons = |loading, has_resume, show_secondary_play, opening| DetailsButtons {
            loading,
            has_resume,
            show_secondary_play,
            opening,
            coming_soon: false,
            has_trailer: false,
            skip_ahead_off: false,
        };
        assert_eq!(
            buttons(false, false, false, false).order(),
            [
                DetailsAction::Play,
                DetailsAction::Bookmark,
                DetailsAction::Back
            ]
        );
        assert_eq!(
            buttons(false, true, false, false).order(),
            [
                DetailsAction::Resume,
                DetailsAction::Bookmark,
                DetailsAction::Back
            ]
        );
        assert_eq!(
            buttons(false, true, true, true).order(),
            [
                DetailsAction::Resume,
                DetailsAction::Play,
                DetailsAction::Bookmark,
                DetailsAction::Back,
                DetailsAction::PlayNow
            ]
        );
        assert_eq!(
            buttons(true, true, true, false).order(),
            [DetailsAction::Back]
        );
    }

    #[test]
    fn place_of_keeps_each_button_when_resume_comes_or_goes() {
        let buttons = |has_resume, show_secondary_play| DetailsButtons {
            loading: false,
            has_resume,
            show_secondary_play,
            opening: false,
            coming_soon: false,
            has_trailer: true,
            skip_ahead_off: false,
        };
        let play = buttons(false, false); // Play, Library, Trailer, Back
        let resume = buttons(true, false); // Resume, Library, Trailer, Back
        let both = buttons(true, true); // Resume, Play, Library, Trailer, Back
        let places = |after: DetailsButtons, before| {
            (0..5)
                .map(|col| after.place_of(before, col))
                .collect::<Vec<_>>()
        };
        assert_eq!(places(both, play), [0, 2, 3, 4, 0], "nothing was at 4");
        assert_eq!(places(resume, play), [0, 1, 2, 3, 0]);
        assert_eq!(
            places(resume, both),
            [0, 0, 1, 2, 3],
            "the second Play is gone: Resume plays that episode"
        );
        assert_eq!(places(play, both), [0, 0, 1, 2, 3]);
        assert_eq!(play.place_of(play, -1), 0);
    }

    #[test]
    fn details_buttons_announced_title_has_no_play_or_resume() {
        let announced = DetailsButtons {
            loading: false,
            has_resume: true,
            show_secondary_play: true,
            opening: false,
            coming_soon: true,
            has_trailer: true,
            skip_ahead_off: true,
        };
        assert_eq!(
            announced.order(),
            [
                DetailsAction::Bookmark,
                DetailsAction::Trailer,
                DetailsAction::Back
            ],
            "an announced title can still show its trailer"
        );
    }

    #[test]
    fn details_buttons_the_notice_about_sources_that_cant_skip_ahead_follows_play_now() {
        let opening = DetailsButtons {
            loading: false,
            has_resume: false,
            show_secondary_play: false,
            opening: true,
            coming_soon: false,
            has_trailer: false,
            skip_ahead_off: true,
        };
        assert_eq!(
            opening.order(),
            [
                DetailsAction::Play,
                DetailsAction::Bookmark,
                DetailsAction::Back,
                DetailsAction::PlayNow,
                DetailsAction::SkipAheadSetting
            ]
        );
        let not_opening = DetailsButtons {
            opening: false,
            ..opening
        };
        assert!(!not_opening
            .order()
            .contains(&DetailsAction::SkipAheadSetting));
    }

    #[test]
    fn columns_for_width_fits_whole_tiles() {
        assert_eq!(columns_for_width(760.0), 3);
        assert_eq!(columns_for_width(1920.0), 10);
        assert_eq!(columns_for_width(100.0), 1);
    }
}
