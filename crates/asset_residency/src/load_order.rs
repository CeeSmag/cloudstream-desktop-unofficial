//! The order to ask a newest-first (LIFO) loader for missing items, so the one at the centre of
//! the visible area is served first and those at the edges last.

use std::ops::Range;

/// Returns `indices` ordered farthest from the centre of `visible` first, so a loader that serves
/// the newest request first starts at the centre. Equally far items keep reading order: the
/// earlier one is served first.
pub fn nearest_centre_last(
    indices: impl IntoIterator<Item = usize>,
    visible: Range<usize>,
) -> Vec<usize> {
    // Doubled to stay in whole numbers: the centre of 0..3 is 1.5.
    let centre_twice = visible.start.saturating_add(visible.end);
    let distance = |index: usize| {
        index
            .saturating_mul(2)
            .saturating_add(1)
            .abs_diff(centre_twice)
    };
    let mut ordered: Vec<usize> = indices.into_iter().collect();
    ordered.sort_unstable_by(|left, right| {
        distance(*right)
            .cmp(&distance(*left))
            .then_with(|| right.cmp(left))
    });
    ordered
}

#[cfg(test)]
mod tests {
    use super::nearest_centre_last;

    #[test]
    fn the_centre_comes_last_and_the_edges_first() {
        assert_eq!(nearest_centre_last(0..5, 0..5), [4, 0, 3, 1, 2]);
    }

    #[test]
    fn items_outside_the_visible_area_come_before_every_visible_one() {
        let order = nearest_centre_last([0, 1, 2, 3, 10, 11], 2..4);
        assert_eq!(order.last(), Some(&2));
        assert_eq!(order.first(), Some(&11));
    }

    #[test]
    fn equally_far_items_are_served_in_reading_order() {
        // 1 and 2 are both half an item from the centre of 0..4: 1 must be served first (last).
        assert_eq!(nearest_centre_last([1, 2], 0..4), [2, 1]);
    }

    #[test]
    fn an_empty_visible_area_orders_around_its_start() {
        assert_eq!(nearest_centre_last([0, 3, 1], 0..0), [3, 1, 0]);
        assert!(nearest_centre_last([], 0..10).is_empty());
    }
}
