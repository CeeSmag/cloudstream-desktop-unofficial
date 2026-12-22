//! Puts Home rows that arrive in any order back in the provider's order.

use super::home_loading::HomeShelf;
use super::home_refresh::FailedRow;

/// The rows of one Home load, as they come in.
pub(crate) struct ArrivedRows {
    names: Vec<String>,
    /// Each row's shelves; `Some(None)` for a row that could not be read.
    rows: Vec<Option<Option<Vec<HomeShelf>>>>,
    /// Rows already handed out: every row before this one has arrived.
    handed_out: usize,
}

impl ArrivedRows {
    /// Waits for the rows called `names`.
    pub(crate) fn new(names: Vec<String>) -> Self {
        Self {
            rows: names.iter().map(|_| None).collect(),
            names,
            handed_out: 0,
        }
    }

    /// Takes in row `index` and returns the shelves that can go on screen now: those of every row
    /// up to the first one still missing. Empty once the last row is here ([`Self::finish`] has
    /// them all then).
    pub(crate) fn add(&mut self, index: usize, shelves: Option<Vec<HomeShelf>>) -> Vec<HomeShelf> {
        if let Some(row) = self.rows.get_mut(index) {
            *row = Some(shelves);
        }
        if self.rows.iter().all(Option::is_some) {
            return Vec::new();
        }
        let ready = self.rows.iter().skip(self.handed_out);
        let ready: Vec<_> = ready.map_while(Option::as_ref).collect();
        self.handed_out += ready.len();
        ready.into_iter().flatten().flatten().cloned().collect()
    }

    /// Every shelf in the provider's order, and the rows that could not be read. A row that never
    /// arrived counts as not read.
    pub(crate) fn finish(self) -> (Vec<HomeShelf>, Vec<FailedRow>) {
        let mut shelves = Vec::new();
        let mut failed = Vec::new();
        for (name, row) in self.names.into_iter().zip(self.rows) {
            match row.flatten() {
                Some(mut read) => shelves.append(&mut read),
                None => failed.push(FailedRow {
                    entry: name,
                    before: shelves.len(),
                }),
            }
        }
        (shelves, failed)
    }
}

#[cfg(test)]
mod tests {
    use core_model::MainPageEntry;

    use super::*;

    fn row(title: &str) -> Option<Vec<HomeShelf>> {
        Some(vec![HomeShelf {
            title: title.to_owned(),
            items: Vec::new(),
            provider: "SampleCine".to_owned(),
            entry: MainPageEntry::default(),
            section_index: 0,
            has_next: false,
        }])
    }

    fn waiting_for(count: usize) -> ArrivedRows {
        ArrivedRows::new((0..count).map(|index| index.to_string()).collect())
    }

    fn titles(shelves: &[HomeShelf]) -> Vec<&str> {
        shelves.iter().map(|shelf| shelf.title.as_str()).collect()
    }

    #[test]
    fn add_holds_a_row_back_until_the_ones_before_it_are_here() {
        let mut rows = waiting_for(4);
        assert!(rows.add(1, row("1")).is_empty());
        assert_eq!(titles(&rows.add(0, row("0"))), ["0", "1"]);
        assert!(rows.add(3, row("3")).is_empty());
        assert!(rows.add(2, row("2")).is_empty(), "the last row: finish");
        assert_eq!(titles(&rows.finish().0), ["0", "1", "2", "3"]);
    }

    #[test]
    fn a_row_that_failed_does_not_hold_the_others_back() {
        let mut rows = waiting_for(4);
        assert!(rows.add(0, None).is_empty());
        assert_eq!(titles(&rows.add(1, row("1"))), ["1"]);
        let (shelves, failed) = rows.finish();
        assert_eq!(titles(&shelves), ["1"]);
        let places: Vec<_> = failed
            .iter()
            .map(|row| (row.entry.as_str(), row.before))
            .collect();
        assert_eq!(places, [("0", 0), ("2", 1), ("3", 1)]);
    }

    #[test]
    fn every_order_of_arrival_shows_the_same_home() {
        let mut order = [0, 1, 2, 3, 4];
        for turn in 0..120 {
            // Walks through all 120 orders of five rows.
            let mut rows = waiting_for(5);
            let mut shown = Vec::new();
            for index in order {
                shown.extend(rows.add(index, row(&index.to_string())));
            }
            let (all, failed) = rows.finish();
            assert_eq!(titles(&all), ["0", "1", "2", "3", "4"], "turn {turn}");
            assert!(titles(&all).starts_with(&titles(&shown)));
            assert!(failed.is_empty());
            next_permutation(&mut order);
        }
    }

    fn next_permutation(order: &mut [usize]) {
        let Some(pivot) = order.windows(2).rposition(|pair| pair[0] < pair[1]) else {
            order.reverse();
            return;
        };
        let after = order.iter().rposition(|&value| value > order[pivot]);
        order.swap(pivot, after.expect("a larger value follows the pivot"));
        order[pivot + 1..].reverse();
    }
}
