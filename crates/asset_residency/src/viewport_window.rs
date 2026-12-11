//! Pure viewport window calculations: which items of a scroll area to load and which to keep.
//!
//! Computes two nested index ranges from a scrollable container's `(scroll_y, viewport_height)`:
//! - `hydrate`: visible items plus a small overscan buffer ahead/behind the viewport.
//! - `keep`: a wider hysteresis band (`keep_margin >= overscan`) so small scroll reversals never
//!   evict and re-decode the same rows.

use std::ops::Range;

/// Inclusive-start, exclusive-end bounds for hydration and retention along one scroll axis.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct WindowBounds {
    /// First item to load.
    pub hydrate_start: usize,
    /// One past the last item to load.
    pub hydrate_end: usize,
    /// First item whose picture is kept.
    pub keep_start: usize,
    /// One past the last item whose picture is kept.
    pub keep_end: usize,
}

impl WindowBounds {
    /// Range of indices that should be hydrated (loaded / applied if missing).
    pub fn hydrate_range(self) -> Range<usize> {
        self.hydrate_start..self.hydrate_end
    }

    /// Range of indices whose decoded artwork should remain pinned and attached.
    pub fn keep_range(self) -> Range<usize> {
        self.keep_start..self.keep_end
    }

    /// Whether `index` lies inside the retention band.
    pub fn contains_keep(self, index: usize) -> bool {
        index >= self.keep_start && index < self.keep_end
    }

    /// Whether `index` lies inside the hydration band.
    pub fn contains_hydrate(self, index: usize) -> bool {
        index >= self.hydrate_start && index < self.hydrate_end
    }
}

/// Geometry of a vertical scrollable list or grid row stack.
#[derive(Debug, Clone, Copy)]
pub struct ViewportMetrics {
    /// Slint `content-y` (0 at top, negative when scrolled down).
    pub scroll_y: f32,
    /// Slint `visible-height` (`<= 0` before layout completes or in headless tests).
    pub viewport_height: f32,
    /// Pixels of header content above item 0 inside the same scroll container.
    pub header_offset: f32,
    /// Vertical pitch of one item or grid row in logical pixels.
    pub item_pitch: f32,
    /// Total number of items or grid rows.
    pub total_items: usize,
    /// Extra items/rows beyond the visible viewport to hydrate proactively.
    pub overscan: usize,
    /// Extra items/rows beyond the visible viewport to keep before evicting.
    pub keep_margin: usize,
    /// Items/rows treated as visible when `viewport_height <= 0` (before layout).
    pub fallback_visible: usize,
}

/// Computes the hydrate and keep windows for `metrics`.
pub fn compute_window(metrics: &ViewportMetrics) -> WindowBounds {
    if metrics.total_items == 0 || !metrics.item_pitch.is_finite() || metrics.item_pitch <= 0.0 {
        return WindowBounds::default();
    }
    let (vis_start, vis_end) = visible_span(metrics);
    let keep_margin = metrics.keep_margin.max(metrics.overscan);
    WindowBounds {
        hydrate_start: vis_start.saturating_sub(metrics.overscan),
        hydrate_end: vis_end
            .saturating_add(metrics.overscan)
            .min(metrics.total_items),
        keep_start: vis_start.saturating_sub(keep_margin),
        keep_end: vis_end.saturating_add(keep_margin).min(metrics.total_items),
    }
}

/// Converts a row-level [`WindowBounds`] into flat item-index bounds for a `columns`-wide grid.
pub fn row_window_to_items(rows: WindowBounds, columns: usize, total_items: usize) -> WindowBounds {
    let cols = columns.max(1);
    WindowBounds {
        hydrate_start: rows.hydrate_start.saturating_mul(cols).min(total_items),
        hydrate_end: rows.hydrate_end.saturating_mul(cols).min(total_items),
        keep_start: rows.keep_start.saturating_mul(cols).min(total_items),
        keep_end: rows.keep_end.saturating_mul(cols).min(total_items),
    }
}

/// True when the top band of height `band_height` is still near enough to the viewport to keep
/// its artwork hydrated (always true before layout when `viewport_height <= 0`).
pub fn is_top_band_visible(
    scroll_y: f32,
    viewport_height: f32,
    band_height: f32,
    margin: f32,
) -> bool {
    if !viewport_height.is_finite() || viewport_height <= 0.0 {
        return true;
    }
    let scrolled = if scroll_y.is_finite() {
        (-scroll_y).max(0.0)
    } else {
        0.0
    };
    scrolled < band_height.max(0.0) + margin.max(0.0)
}

fn visible_span(metrics: &ViewportMetrics) -> (usize, usize) {
    if !metrics.viewport_height.is_finite() || metrics.viewport_height <= 0.0 {
        return (0, metrics.fallback_visible.min(metrics.total_items));
    }
    let scroll_top = if metrics.scroll_y.is_finite() {
        (-metrics.scroll_y).max(0.0)
    } else {
        0.0
    };
    let scroll_bottom = scroll_top + metrics.viewport_height;
    let header = metrics.header_offset.max(0.0);
    let rel_top = (scroll_top - header).max(0.0);
    let rel_bottom = (scroll_bottom - header).max(0.0);
    let start = float_to_index((rel_top / metrics.item_pitch).floor()).min(metrics.total_items);
    let end = float_to_index((rel_bottom / metrics.item_pitch).ceil()).min(metrics.total_items);
    (start, end)
}

#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn float_to_index(value: f32) -> usize {
    if !value.is_finite() || value <= 0.0 {
        0
    } else if value >= (usize::MAX as f32) {
        usize::MAX
    } else {
        value as usize
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn channel_metrics(scroll_y: f32, viewport_height: f32, total_items: usize) -> ViewportMetrics {
        ViewportMetrics {
            scroll_y,
            viewport_height,
            header_offset: 0.0,
            item_pitch: 60.0,
            total_items,
            overscan: 10,
            keep_margin: 30,
            fallback_visible: 15,
        }
    }

    #[test]
    fn empty_or_invalid_pitch_returns_empty_bounds() {
        assert_eq!(
            compute_window(&channel_metrics(0.0, 600.0, 0)),
            WindowBounds::default()
        );
        let mut bad_pitch = channel_metrics(0.0, 600.0, 100);
        bad_pitch.item_pitch = 0.0;
        assert_eq!(compute_window(&bad_pitch), WindowBounds::default());
        bad_pitch.item_pitch = f32::NAN;
        assert_eq!(compute_window(&bad_pitch), WindowBounds::default());
    }

    #[test]
    fn zero_viewport_height_falls_back_to_initial_visible_window() {
        let bounds = compute_window(&channel_metrics(0.0, 0.0, 500));
        assert_eq!(bounds.hydrate_range(), 0..25);
        assert_eq!(bounds.keep_range(), 0..45);
        assert!(bounds.contains_hydrate(0));
        assert!(!bounds.contains_hydrate(25));
        assert!(bounds.contains_keep(44));
        assert!(!bounds.contains_keep(45));
    }

    #[test]
    fn scrolled_list_computes_exact_hydrate_and_keep_hysteresis() {
        // 600px viewport / 60px pitch = 10 rows visible; scrolled to row 100 (scroll_y = -6000).
        let bounds = compute_window(&channel_metrics(-6000.0, 600.0, 500));
        assert_eq!(bounds.hydrate_range(), 90..120);
        assert_eq!(bounds.keep_range(), 70..140);
    }

    #[test]
    fn header_offset_shifts_visible_range_and_clamps_to_total() {
        let metrics = ViewportMetrics {
            scroll_y: 0.0,
            viewport_height: 800.0,
            header_offset: 600.0,
            item_pitch: 366.0,
            total_items: 12,
            overscan: 1,
            keep_margin: 2,
            fallback_visible: 3,
        };
        // Visible pixels 0..800 -> relative to shelf 0 is 0..200 -> 1 shelf visible (0..1).
        let bounds = compute_window(&metrics);
        assert_eq!(bounds.hydrate_range(), 0..2);
        assert_eq!(bounds.keep_range(), 0..3);

        // Near bottom: clamps cleanly at total_items = 12.
        let bottom = ViewportMetrics {
            scroll_y: -4500.0,
            ..metrics
        };
        let bounds = compute_window(&bottom);
        assert_eq!(bounds.hydrate_end, 12);
        assert_eq!(bounds.keep_end, 12);
        assert!(bounds.keep_start <= bounds.hydrate_start);
    }

    #[test]
    fn row_window_to_items_scales_by_columns_and_clamps_last_partial_row() {
        let rows = WindowBounds {
            hydrate_start: 1,
            hydrate_end: 3,
            keep_start: 0,
            keep_end: 4,
        };
        let items = row_window_to_items(rows, 4, 14);
        assert_eq!(items.hydrate_range(), 4..12);
        assert_eq!(items.keep_range(), 0..14);
    }

    #[test]
    fn top_band_visibility_handles_unlaid_out_and_scrolled_states() {
        assert!(is_top_band_visible(-2000.0, 0.0, 540.0, 240.0));
        assert!(is_top_band_visible(-700.0, 800.0, 540.0, 240.0));
        assert!(!is_top_band_visible(-800.0, 800.0, 540.0, 240.0));
    }
}
