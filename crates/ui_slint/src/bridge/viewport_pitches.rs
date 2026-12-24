//! Where items sit in each scroll area: the pitches come from the layout's own sizes
//! (`ui/viewport_layout.slint`, read here so the layout and this arithmetic cannot drift apart);
//! the heights above a list depend on content (wrapping filters, banners) and are estimates,
//! whose constant error the overscan absorbs.

use slint::ComponentHandle;

use crate::{CloudStream, ViewportLayout};

/// Estimated height above the Browse grid (title, kind switch, genre filters).
pub(crate) const BROWSE_GRID_TOP: f32 = 200.0;
/// Estimated height above the Search and Library grids.
pub(crate) const RESULTS_GRID_TOP: f32 = 10.0;
/// Estimated height above the expanded shelf's grid, below its shelf heading.
pub(crate) const EXPANDED_GRID_TOP: f32 = 44.0;
/// Estimated height above the installed plugins: their heading.
pub(crate) const INSTALLED_TOP: f32 = 48.0;
/// Estimated height above the plugins to install, without the installed ones between.
pub(crate) const CATALOG_TOP: f32 = 140.0;

/// The distance from one item (or row of items) to the next, per scroll area, in logical pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Pitches {
    /// One Home shelf: heading, gap, poster row, band spacing.
    pub(crate) home_shelf: f32,
    /// The Continue watching band.
    pub(crate) home_continue: f32,
    /// One poster grid row.
    pub(crate) grid_row: f32,
    /// One live channel row.
    pub(crate) channel_row: f32,
    /// One row of repository or plugin tiles.
    pub(crate) extension_row: f32,
    /// One row of episode cards.
    pub(crate) episode_row: f32,
    /// One poster tile, sideways.
    pub(crate) tile: f32,
}

impl Pitches {
    /// The pitches of the layout `ui` draws.
    pub(crate) fn of(ui: &CloudStream) -> Self {
        let layout = ui.global::<ViewportLayout>();
        let band = layout.get_shelf_header_height()
            + layout.get_poster_row_height()
            + layout.get_home_band_spacing();
        Self {
            home_shelf: band + layout.get_shelf_header_gap(),
            home_continue: band + layout.get_continue_header_gap(),
            grid_row: layout.get_grid_row_step(),
            channel_row: layout.get_channel_step(),
            extension_row: layout.get_extension_tile_height() + layout.get_extension_tile_gap(),
            episode_row: layout.get_episode_card_height() + layout.get_episode_gap(),
            tile: layout.get_tile_step(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Pitches;
    use crate::bridge::test_bridge::TestBridge;

    #[test]
    fn pitches_are_read_from_the_layout_sizes() {
        let bridge = TestBridge::new("viewport_pitches_layout");
        assert_eq!(
            Pitches::of(&bridge.ui),
            Pitches {
                home_shelf: 366.0,
                home_continue: 364.0,
                grid_row: 286.0,
                channel_row: 60.0,
                extension_row: 86.0,
                episode_row: 118.0,
                tile: 172.0,
            }
        );
    }
}
