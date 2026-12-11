//! Pure vertical and horizontal viewport window calculations for the Details screen.
//!
//! Keeps off-screen episode cards, below-the-fold cast portraits, and unbounded horizontal
//! recommendation rows unhydrated until the viewer scrolls near them, and evicts them when
//! scrolled far outside the keep band.

use asset_residency::{compute_window, row_window_to_items, ViewportMetrics, WindowBounds};

/// Approximate vertical offset from the top of Details to the start of the Episodes section
/// (top padding + Back pill + 315px poster hero + section spacing).
const DETAILS_HERO_HEIGHT: f32 = 430.0;
/// Section heading + divider height before episode card row 0.
const EPISODES_HEADER_HEIGHT: f32 = 98.0;
/// Total vertical height of the Cast section (top padding + heading + 140px portrait strip).
const CAST_BAND_HEIGHT: f32 = 220.0;
/// Total vertical height of the Recommendations section (top padding + heading + 294px PosterRow).
const RECS_BAND_HEIGHT: f32 = 372.0;
/// Fallback vertical viewport height before Slint reports the first layout size.
const FALLBACK_VIEWPORT_HEIGHT: f32 = 800.0;
/// Fallback horizontal width for the Recommendations row before first layout.
const FALLBACK_REC_WIDTH: f32 = 1200.0;
/// Vertical overscan in logical pixels ahead/behind the viewport for hydrating Cast/Recommendations.
const BAND_HYDRATE_MARGIN: f32 = 180.0;
/// Wider vertical hysteresis margin before evicting already-hydrated Cast/Recommendations.
const BAND_KEEP_MARGIN: f32 = 420.0;

/// Inputs describing the Details page's scroll offsets and content counts.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct DetailsLayoutMetrics {
    /// Vertical `ScrollView.content-y` (0 at top, negative when scrolled down).
    pub(crate) scroll_y: f32,
    /// Vertical `ScrollView.visible-height` (`<= 0` before layout completes).
    pub(crate) viewport_height: f32,
    /// Number of episode cards in the currently shown chunk (0 when coming soon or movie).
    pub(crate) episode_count: usize,
    /// Multi-column episode grid column count.
    pub(crate) episode_columns: usize,
    /// Number of cast portrait items shown on the page.
    pub(crate) cast_count: usize,
    /// Number of recommendation poster items shown on the page.
    pub(crate) recommendation_count: usize,
    /// Horizontal `PosterRow.content-x` of Recommendations (0 at left, negative scrolled right).
    pub(crate) rec_scroll_x: f32,
    /// Horizontal visible width of the Recommendations `PosterRow` (`<= 0` before layout).
    pub(crate) rec_viewport_width: f32,
    /// Vertical pitch of one row of episode cards (`ui/viewport_layout.slint`).
    pub(crate) episode_row_pitch: f32,
    /// Horizontal pitch of one recommendation tile (`ui/viewport_layout.slint`).
    pub(crate) tile_step: f32,
}

/// Which Details artwork rows should be hydrated and kept for the current viewport.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct DetailsVisibility {
    /// Visible + overscan / keep index bounds for the current episode chunk.
    pub(crate) episodes: WindowBounds,
    /// Whether the Cast strip is close enough to hydrate missing portraits.
    pub(crate) hydrate_cast: bool,
    /// Whether already-hydrated Cast portraits should be retained (wider hysteresis band).
    pub(crate) keep_cast: bool,
    /// Visible + overscan / keep horizontal tile bounds for Recommendations (empty when off-screen).
    pub(crate) recommendations: WindowBounds,
}

/// Computes which Details sections and item windows are active for `metrics`.
pub(crate) fn compute_details_visibility(metrics: &DetailsLayoutMetrics) -> DetailsVisibility {
    let viewport_h = effective_height(metrics.viewport_height);
    let scroll_top = scroll_offset(metrics.scroll_y);
    let cols = metrics.episode_columns.max(1);
    let episode_rows = metrics.episode_count.div_ceil(cols);
    let episodes = episode_window(metrics, viewport_h, cols, episode_rows);
    let cast_top = DETAILS_HERO_HEIGHT
        + episodes_section_height(
            metrics.episode_count,
            episode_rows,
            metrics.episode_row_pitch,
        );
    let cast_h = if metrics.cast_count > 0 {
        CAST_BAND_HEIGHT
    } else {
        0.0
    };
    let (hydrate_cast, keep_cast) = cast_visibility(
        metrics.cast_count,
        scroll_top,
        viewport_h,
        (cast_top, cast_top + cast_h),
    );
    let recs_top = cast_top + cast_h;
    let recommendations = recommendation_window(
        metrics,
        scroll_top,
        viewport_h,
        (recs_top, recs_top + RECS_BAND_HEIGHT),
    );
    DetailsVisibility {
        episodes,
        hydrate_cast,
        keep_cast,
        recommendations,
    }
}

fn episodes_section_height(episode_count: usize, episode_rows: usize, row_pitch: f32) -> f32 {
    if episode_count == 0 {
        return 0.0;
    }
    #[allow(clippy::cast_precision_loss)]
    {
        EPISODES_HEADER_HEIGHT + (episode_rows as f32) * row_pitch
    }
}

fn cast_visibility(
    cast_count: usize,
    scroll_top: f32,
    viewport_h: f32,
    band: (f32, f32),
) -> (bool, bool) {
    if cast_count == 0 {
        return (false, false);
    }
    (
        band_intersects(scroll_top, viewport_h, band, BAND_HYDRATE_MARGIN),
        band_intersects(scroll_top, viewport_h, band, BAND_KEEP_MARGIN),
    )
}

fn episode_window(
    metrics: &DetailsLayoutMetrics,
    viewport_h: f32,
    cols: usize,
    episode_rows: usize,
) -> WindowBounds {
    if metrics.episode_count == 0 {
        return WindowBounds::default();
    }
    let rows = compute_window(&ViewportMetrics {
        scroll_y: metrics.scroll_y,
        viewport_height: viewport_h,
        header_offset: DETAILS_HERO_HEIGHT + EPISODES_HEADER_HEIGHT,
        item_pitch: metrics.episode_row_pitch,
        total_items: episode_rows,
        overscan: 1,
        keep_margin: 2,
        fallback_visible: 3,
    });
    row_window_to_items(rows, cols, metrics.episode_count)
}

fn recommendation_window(
    metrics: &DetailsLayoutMetrics,
    scroll_top: f32,
    viewport_h: f32,
    vertical_band: (f32, f32),
) -> WindowBounds {
    if metrics.recommendation_count == 0 {
        return WindowBounds::default();
    }
    let vertical_keep = band_intersects(scroll_top, viewport_h, vertical_band, BAND_KEEP_MARGIN);
    if !vertical_keep {
        return WindowBounds::default();
    }
    let horizontal = compute_window(&ViewportMetrics {
        scroll_y: metrics.rec_scroll_x,
        viewport_height: effective_rec_width(metrics.rec_viewport_width),
        header_offset: 10.0,
        item_pitch: metrics.tile_step,
        total_items: metrics.recommendation_count,
        overscan: 3,
        keep_margin: 6,
        fallback_visible: 8,
    });
    let vertical_hydrate =
        band_intersects(scroll_top, viewport_h, vertical_band, BAND_HYDRATE_MARGIN);
    if vertical_hydrate {
        horizontal
    } else {
        // Inside vertical keep hysteresis band, outside hydrate band: keep existing tiles only.
        WindowBounds {
            hydrate_start: 0,
            hydrate_end: 0,
            keep_start: horizontal.keep_start,
            keep_end: horizontal.keep_end,
        }
    }
}

fn effective_height(viewport_height: f32) -> f32 {
    if viewport_height.is_finite() && viewport_height > 0.0 {
        viewport_height
    } else {
        FALLBACK_VIEWPORT_HEIGHT
    }
}

fn effective_rec_width(width: f32) -> f32 {
    if width.is_finite() && width > 0.0 {
        width
    } else {
        FALLBACK_REC_WIDTH
    }
}

fn scroll_offset(scroll_y: f32) -> f32 {
    if scroll_y.is_finite() {
        (-scroll_y).max(0.0)
    } else {
        0.0
    }
}

fn band_intersects(scroll_top: f32, viewport_h: f32, band: (f32, f32), margin: f32) -> bool {
    let view_top = (scroll_top - margin).max(0.0);
    let view_bottom = scroll_top + viewport_h + margin;
    band.1 > view_top && band.0 < view_bottom
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The layout's episode row and tile pitches (`ui/viewport_layout.slint`).
    const LAYOUT_EPISODE_ROW: f32 = 118.0;
    const LAYOUT_TILE: f32 = 172.0;

    fn series_metrics(scroll_y: f32) -> DetailsLayoutMetrics {
        DetailsLayoutMetrics {
            scroll_y,
            viewport_height: 800.0,
            episode_count: 20,
            episode_columns: 3,
            cast_count: 20,
            recommendation_count: 50,
            rec_scroll_x: 0.0,
            rec_viewport_width: 1100.0,
            episode_row_pitch: LAYOUT_EPISODE_ROW,
            tile_step: LAYOUT_TILE,
        }
    }

    #[test]
    fn series_at_top_hydrates_only_initial_episodes_and_defers_cast_and_recommendations() {
        let vis = compute_details_visibility(&series_metrics(0.0));
        assert!(vis.episodes.hydrate_end > 0);
        assert!(
            vis.episodes.hydrate_end < 20,
            "below-fold episodes deferred"
        );
        assert!(!vis.hydrate_cast, "cast sits below 7 episode rows");
        assert!(!vis.keep_cast);
        assert_eq!(vis.recommendations, WindowBounds::default());
    }

    #[test]
    fn scrolling_to_bottom_hydrates_cast_and_bounded_recommendations_and_evicts_top_episodes() {
        // 7 rows * 118 + 98 + 430 = 1354px -> cast 1354..1574, recs 1574..1946.
        let vis = compute_details_visibility(&series_metrics(-1300.0));
        assert!(vis.hydrate_cast);
        assert!(vis.keep_cast);
        assert_eq!(vis.recommendations.hydrate_start, 0);
        assert!(
            vis.recommendations.hydrate_end < 15,
            "only visible horizontal recommendations hydrate, not all 50: {:?}",
            vis.recommendations
        );
        assert!(
            vis.episodes.keep_start > 0,
            "top episode rows scrolled far above are evicted"
        );
    }

    #[test]
    fn horizontal_scroll_shifts_recommendations_window_and_evicts_left_tiles() {
        let mut metrics = series_metrics(-1300.0);
        metrics.rec_scroll_x = -3440.0; // ~20 tiles to the right
        let vis = compute_details_visibility(&metrics);
        assert!(!vis.recommendations.contains_keep(0));
        assert!(vis.recommendations.contains_hydrate(20));
        assert!(!vis.recommendations.contains_hydrate(45));
    }

    #[test]
    fn movie_without_episodes_hydrates_visible_cast_and_recommendations_at_top() {
        let metrics = DetailsLayoutMetrics {
            scroll_y: 0.0,
            viewport_height: 800.0,
            episode_count: 0,
            episode_columns: 3,
            cast_count: 10,
            recommendation_count: 30,
            rec_scroll_x: 0.0,
            rec_viewport_width: 1100.0,
            episode_row_pitch: LAYOUT_EPISODE_ROW,
            tile_step: LAYOUT_TILE,
        };
        let vis = compute_details_visibility(&metrics);
        assert_eq!(vis.episodes, WindowBounds::default());
        assert!(vis.hydrate_cast);
        assert!(vis.recommendations.hydrate_end > 0);
        assert!(vis.recommendations.hydrate_end < 15);
    }
}
