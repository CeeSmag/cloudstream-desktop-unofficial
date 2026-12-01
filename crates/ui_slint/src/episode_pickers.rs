//! The row of pickers above a title's episodes, for keyboard and remote focus: the Dub / Sub
//! pills (when the title has more than one language group), then the season pills (when there
//! are 2 to [`MAX_SEASON_TABS`] seasons; more seasons use a drop-down that is not focused this way).
//!
//! `details.slint` (`pickers-row`) and `details_episodes.slint` follow the same rules.

use crate::episode_groups::MAX_SEASON_TABS;

/// How many pills of each kind the picker row shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct EpisodePickers {
    dubs: usize,
    seasons: usize,
}

/// One pill of the picker row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PickerPill {
    /// The `index`th language group.
    Dub(usize),
    /// The `index`th season label.
    Season(usize),
}

impl EpisodePickers {
    /// The pills shown for `dub_count` language groups and `season_count` seasons.
    pub(crate) fn new(dub_count: usize, season_count: usize) -> Self {
        Self {
            dubs: if dub_count > 1 { dub_count } else { 0 },
            seasons: if season_count > 1 && season_count <= MAX_SEASON_TABS {
                season_count
            } else {
                0
            },
        }
    }

    /// Number of focusable pills; 0 means the row is not shown to focus.
    pub(crate) fn len(self) -> usize {
        self.dubs + self.seasons
    }

    /// The pill at focus column `column`.
    pub(crate) fn pill(self, column: usize) -> Option<PickerPill> {
        if column < self.dubs {
            Some(PickerPill::Dub(column))
        } else if column < self.len() {
            Some(PickerPill::Season(column - self.dubs))
        } else {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pickers_one_group_and_one_season_show_no_row() {
        assert_eq!(EpisodePickers::new(1, 1).len(), 0);
        assert_eq!(EpisodePickers::new(0, 0).pill(0), None);
    }

    #[test]
    fn pickers_dub_pills_come_before_season_pills() {
        let pickers = EpisodePickers::new(2, 3);
        assert_eq!(pickers.len(), 5);
        assert_eq!(pickers.pill(0), Some(PickerPill::Dub(0)));
        assert_eq!(pickers.pill(1), Some(PickerPill::Dub(1)));
        assert_eq!(pickers.pill(2), Some(PickerPill::Season(0)));
        assert_eq!(pickers.pill(4), Some(PickerPill::Season(2)));
        assert_eq!(pickers.pill(5), None);
    }

    #[test]
    fn pickers_many_seasons_use_the_drop_down_so_only_dub_pills_focus() {
        let pickers = EpisodePickers::new(2, MAX_SEASON_TABS + 1);
        assert_eq!(pickers.len(), 2);
        assert_eq!(pickers.pill(2), None);
    }

    #[test]
    fn pickers_seasons_alone_keep_their_columns() {
        let pickers = EpisodePickers::new(1, 2);
        assert_eq!(pickers.pill(0), Some(PickerPill::Season(0)));
        assert_eq!(pickers.len(), 2);
    }
}
