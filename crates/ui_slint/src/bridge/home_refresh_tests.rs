//! The rules of an in-place refresh: which shelves are kept, added, removed and in what order.

use core_model::MainPageEntry;

use super::*;

fn shelf(name: &str, titles: &[&str]) -> HomeShelf {
    HomeShelf {
        title: name.to_owned(),
        items: titles.iter().map(|title| result(title)).collect(),
        provider: "SampleCine".to_owned(),
        entry: MainPageEntry {
            name: name.to_owned(),
            ..MainPageEntry::default()
        },
        section_index: 0,
        has_next: false,
    }
}

fn result(title: &str) -> SearchResult {
    SearchResult {
        name: title.to_owned(),
        url: format!("https://samplecine.test/{title}"),
        poster_url: Some(format!("https://img.test/{title}.jpg")),
        api_name: "SampleCine".to_owned(),
        ..SearchResult::default()
    }
}

fn picture() -> Image {
    Image::from_rgb8(slint::SharedPixelBuffer::new(4, 6))
}

fn rows_of(shelves: &[HomeShelf]) -> VecModel<ShelfSection> {
    VecModel::from(shelves.iter().map(shelf_section).collect::<Vec<_>>())
}

fn titles(rows: &VecModel<ShelfSection>) -> Vec<(String, Vec<String>)> {
    rows.iter()
        .map(|row| {
            let tiles = row.items.iter().map(|tile| tile.title.to_string());
            (row.title.to_string(), tiles.collect())
        })
        .collect()
}

fn names(shelves: &[HomeShelf]) -> Vec<&str> {
    shelves.iter().map(|shelf| shelf.title.as_str()).collect()
}

fn content(shelves: Vec<HomeShelf>, failed: &[(&str, usize)]) -> HomeContent {
    HomeContent {
        provider: "SampleCine".to_owned(),
        layout: HomeLayout::Shelves,
        shelves,
        failed: failed
            .iter()
            .map(|(entry, before)| FailedRow {
                entry: (*entry).to_owned(),
                before: *before,
            })
            .collect(),
    }
}

#[test]
fn with_saved_rows_puts_a_failed_row_back_where_it_was() {
    let saved = [shelf("A", &["a"]), shelf("B", &["b"]), shelf("C", &["c"])];
    let kept = |answer: &HomeContent| {
        let shelves = with_saved_rows(&saved, answer);
        names(&shelves).join("")
    };
    let first = content(vec![shelf("B", &["b"]), shelf("C", &["c"])], &[("A", 0)]);
    let middle = content(vec![shelf("A", &["a"]), shelf("C", &["c"])], &[("B", 1)]);
    let last = content(vec![shelf("A", &["a"])], &[("B", 1), ("C", 1)]);
    let unknown = content(vec![shelf("A", &["a"])], &[("New", 1)]);
    assert_eq!(kept(&first), "ABC");
    assert_eq!(kept(&middle), "ABC");
    assert_eq!(kept(&last), "ABC");
    assert_eq!(kept(&unknown), "A");
}

#[test]
fn apply_shelves_ends_with_the_fresh_rows_whatever_changed() {
    let pool = ["A", "B", "C", "D", "E"];
    // Every subset of five shelves turned into every other one, forwards and backwards.
    let pick = |mask: usize, reversed: bool, title: &str| -> Vec<HomeShelf> {
        let mut picked: Vec<HomeShelf> = pool
            .iter()
            .enumerate()
            .filter(|(index, _)| mask & (1 << index) != 0)
            .map(|(_, name)| shelf(name, &[title]))
            .collect();
        if reversed {
            picked.reverse();
        }
        picked
    };
    for old in 0..32 {
        for new in 0..32 {
            for reversed in [false, true] {
                let saved = pick(old, false, "same");
                let fresh = pick(new, reversed, if new % 2 == 0 { "same" } else { "new" });
                let rows = rows_of(&saved);
                apply_shelves(&rows, None, &saved, &fresh);
                assert_eq!(titles(&rows), titles(&rows_of(&fresh)), "{old} -> {new}");
            }
        }
    }
}

#[test]
fn apply_shelves_moves_each_sideways_scroll_with_its_shelf() {
    let saved = [shelf("A", &["a"]), shelf("B", &["b"]), shelf("C", &["c"])];
    let fresh = [shelf("New", &["n"]), shelf("B", &["b"]), shelf("C", &["c"])];
    let rows = rows_of(&saved);
    let offsets = VecModel::from(vec![-1.0, -10.0, -20.0, -30.0]);
    apply_shelves(&rows, Some(&offsets), &saved, &fresh);
    assert_eq!(
        offsets.iter().collect::<Vec<_>>(),
        [-1.0, 0.0, -20.0, -30.0]
    );
}

#[test]
fn update_tiles_keeps_the_picture_of_a_poster_that_moved() {
    let tiles = VecModel::from(poster_rows_from_search(&[result("a"), result("b")]));
    let mut shown = tiles.row_data(1).expect("second tile");
    shown.image = picture();
    tiles.set_row_data(1, shown);
    let fresh = [result("new"), result("a"), result("b")];
    update_tiles(&tiles, poster_rows_from_search(&fresh));
    let widths: Vec<u32> = tiles.iter().map(|tile| tile.image.size().width).collect();
    assert_eq!(widths, [0, 0, 4]);
    update_tiles(&tiles, poster_rows_from_search(&[result("b")]));
    assert_eq!(tiles.row_count(), 1);
    assert_eq!(tiles.row_data(0).expect("tile").image.size().width, 4);
}
