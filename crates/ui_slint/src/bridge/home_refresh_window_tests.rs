//! The saved Home and its refresh on a real window.

use core_model::MainPageEntry;

use crate::bridge::catalog_events::show_home;
use crate::bridge::home_expanded::open_expanded_shelf;
use crate::bridge::home_preview_item::HomePreviewItem;
use crate::bridge::layer_snapshots::HomePreviewSnapshot;
use crate::bridge::test_bridge::TestBridge;
use crate::bridge::viewport_hydration::wire_viewport_events;
use crate::focus_grid::FocusPoint;

use super::*;

fn shelf(name: &str, titles: &[&str]) -> HomeShelf {
    let items = titles.iter().map(|title| SearchResult {
        name: (*title).to_owned(),
        url: format!("https://samplecine.test/{title}"),
        poster_url: Some(format!("https://img.test/{title}.jpg")),
        api_name: "SampleCine".to_owned(),
        ..SearchResult::default()
    });
    HomeShelf {
        title: name.to_owned(),
        items: items.collect(),
        provider: "SampleCine".to_owned(),
        entry: MainPageEntry {
            name: name.to_owned(),
            ..MainPageEntry::default()
        },
        section_index: 0,
        has_next: false,
    }
}

fn saved_home() -> HomePageSnapshot {
    HomePageSnapshot {
        provider: "SampleCine".to_owned(),
        is_live_guide: false,
        shelves: vec![
            shelf("Popular", &["one", "two"]),
            shelf("New", &["three"]),
            shelf("Old", &["four"]),
        ],
        preview: HomePreviewSnapshot {
            provider: "SampleCine".to_owned(),
            slides: vec![HomePreviewItem {
                provider: "SampleCine".to_owned(),
                url: "https://samplecine.test/one".to_owned(),
                title: "one".to_owned(),
                ..HomePreviewItem::default()
            }],
            ..HomePreviewSnapshot::default()
        },
        live_guide_provider: String::new(),
        live_guide_group: 0,
        live_guide_search: String::new(),
    }
}

fn answer(shelves: Vec<HomeShelf>, failed: &[&str]) -> HomeContent {
    let before = shelves.len();
    HomeContent {
        provider: "SampleCine".to_owned(),
        layout: HomeLayout::Shelves,
        shelves,
        failed: failed
            .iter()
            .map(|entry| FailedRow {
                entry: (*entry).to_owned(),
                before,
            })
            .collect(),
    }
}

/// A launch that shows the saved Home of `SampleCine`.
fn saved_home_on_screen(label: &str) -> TestBridge {
    let bridge = TestBridge::new(label);
    bridge.ui.set_selected_provider("SampleCine".into());
    bridge.ui.set_starting(true);
    assert!(show_saved_home(&bridge.ctx, &bridge.ui, saved_home()));
    bridge
}

fn shelf_titles(ui: &CloudStream) -> Vec<String> {
    let shelves = ui.get_home_shelves();
    shelves
        .iter()
        .map(|shelf| shelf.title.to_string())
        .collect()
}

/// Gives the first tile of shelf `shelf` a picture, as the artwork loader does.
fn show_picture(ui: &CloudStream, shelf: usize) {
    let tiles = ui.get_home_shelves().row_data(shelf).expect("shelf").items;
    let mut tile = tiles.row_data(0).expect("tile");
    tile.image = Image::from_rgb8(slint::SharedPixelBuffer::new(200, 300));
    tiles.set_row_data(0, tile);
}

fn picture_width(ui: &CloudStream, shelf: usize) -> u32 {
    let tiles = ui.get_home_shelves().row_data(shelf).expect("shelf").items;
    tiles.row_data(0).expect("tile").image.size().width
}

#[test]
fn the_saved_home_ends_the_start_up_screen() {
    let bridge = saved_home_on_screen("saved_home_shown");
    assert!(!bridge.ui.get_starting());
    assert_eq!(shelf_titles(&bridge.ui), ["Popular", "New", "Old"]);
    assert_eq!(bridge.ui.global::<HomePreview>().get_title(), "one");
}

#[test]
fn a_saved_home_of_another_provider_is_not_shown() {
    let bridge = TestBridge::new("saved_home_other");
    bridge.ui.set_selected_provider("AnotherCine".into());
    bridge.ui.set_starting(true);
    assert!(!show_saved_home(&bridge.ctx, &bridge.ui, saved_home()));
    assert!(bridge.ui.get_starting());
    assert_eq!(bridge.ui.get_home_shelves().row_count(), 0);
}

#[test]
fn a_refresh_keeps_scroll_pictures_and_the_banner() {
    let bridge = saved_home_on_screen("refresh_keeps");
    let ui = &bridge.ui;
    ui.global::<HomeScroll>().set_page_y(-300.0);
    show_picture(ui, 0);
    let model = ui.get_home_shelves();
    let fresh = answer(
        vec![
            shelf("Popular", &["one", "two"]),
            shelf("New", &["five", "three"]),
            shelf("Old", &["four"]),
        ],
        &[],
    );
    show_home(&bridge.ctx, ui, &fresh);
    assert!(ui.get_home_shelves() == model, "the shelves were replaced");
    let new = ui.get_home_shelves().row_data(1).expect("shelf").items;
    assert_eq!(new.row_data(0).expect("tile").title, "five");
    assert_eq!(picture_width(ui, 0), 200);
    assert!((ui.global::<HomeScroll>().get_page_y() + 300.0).abs() < 0.1);
    assert!(ui.global::<HomePreview>().get_has_item());
    assert!(!ui.global::<HomePreview>().get_loading());
}

#[test]
fn a_shelf_that_came_above_moves_scroll_focus_and_the_expanded_shelf() {
    let bridge = saved_home_on_screen("refresh_moves");
    let ui = &bridge.ui;
    open_expanded_shelf(&bridge.ctx, 1);
    screen_rows(ui, FocusScreen::Home);
    let base = ui.get_shelf_row_base();
    let focused = FocusPoint {
        row: base + 1,
        col: 0,
    };
    {
        let mut session = bridge.ctx.session.borrow_mut();
        let grid = session.focus.entry(FocusScreen::Home).or_default();
        grid.set(focused);
    }
    ui.global::<HomeScroll>().set_page_y(-900.0);
    let mut shelves = saved_home().shelves;
    shelves.insert(0, shelf("Today", &["six"]));
    show_home(&bridge.ctx, ui, &answer(shelves, &[]));
    assert_eq!(ui.global::<HomeExpanded>().get_shelf_index(), 2);
    assert_eq!(ui.get_focus_row(), base + 2);
    let moved = ui.global::<HomeScroll>().get_page_y();
    assert!((moved + 900.0 + Pitches::of(ui).home_shelf).abs() < 0.1);
}

#[test]
fn an_expanded_shelf_that_is_gone_closes() {
    let bridge = saved_home_on_screen("refresh_closes");
    open_expanded_shelf(&bridge.ctx, 1);
    let shelves = vec![shelf("Popular", &["one"]), shelf("Old", &["four"])];
    show_home(&bridge.ctx, &bridge.ui, &answer(shelves, &[]));
    let expanded = bridge.ui.global::<HomeExpanded>();
    assert_eq!(expanded.get_shelf_index(), -1);
}

#[test]
fn a_row_that_failed_keeps_its_saved_titles() {
    let bridge = saved_home_on_screen("refresh_failed_row");
    let shelves = vec![shelf("Popular", &["one"]), shelf("New", &["three"])];
    show_home(&bridge.ctx, &bridge.ui, &answer(shelves, &["Old"]));
    assert_eq!(shelf_titles(&bridge.ui), ["Popular", "New", "Old"]);
}

#[test]
fn a_refresh_that_got_nothing_keeps_the_saved_home_and_says_so() {
    let bridge = saved_home_on_screen("refresh_nothing");
    show_home(&bridge.ctx, &bridge.ui, &answer(Vec::new(), &["Popular"]));
    assert_eq!(shelf_titles(&bridge.ui), ["Popular", "New", "Old"]);
    assert_eq!(bridge.ui.get_app_notice(), STALE_HOME_NOTICE);
    // Still the last session's: a later answer goes over it.
    let shelves = vec![shelf("Popular", &["one"])];
    show_home(&bridge.ctx, &bridge.ui, &answer(shelves, &[]));
    assert_eq!(shelf_titles(&bridge.ui), ["Popular"]);
}

#[test]
fn a_refresh_while_a_title_is_open_keeps_failed_rows_on_disk() {
    let bridge = saved_home_on_screen("refresh_background");
    bridge.ui.set_details_title("Example Title".into());
    let shelves = vec![shelf("Popular", &["five"])];
    show_home(&bridge.ctx, &bridge.ui, &answer(shelves, &["New", "Old"]));
    let cache = &bridge.ctx.services.page_cache;
    let kept: HomePageSnapshot = cache.load(PageId::Home).expect("saved");
    let titles: Vec<&str> = kept
        .shelves
        .iter()
        .map(|shelf| shelf.title.as_str())
        .collect();
    assert_eq!(titles, ["Popular", "New", "Old"]);
}

#[test]
fn the_fresh_home_is_saved_for_the_next_launch() {
    let bridge = saved_home_on_screen("refresh_saves");
    let shelves = vec![shelf("Popular", &["five"])];
    show_home(&bridge.ctx, &bridge.ui, &answer(shelves, &[]));
    let cache = &bridge.ctx.services.page_cache;
    let kept: HomePageSnapshot = cache.load(PageId::Home).expect("saved");
    assert_eq!(kept.shelves.len(), 1);
    assert_eq!(kept.provider, "SampleCine");
}

#[test]
fn a_home_saved_while_another_provider_loads_keeps_its_own_name() {
    let bridge = saved_home_on_screen("refresh_switching");
    // The viewer chose another provider; its Home is not here yet and the banner's titles arrive.
    bridge.ui.set_selected_provider("AnotherCine".into());
    crate::bridge::layer_suspend::save_home(&bridge.ctx, &bridge.ui);
    let cache = &bridge.ctx.services.page_cache;
    let kept: HomePageSnapshot = cache.load(PageId::Home).expect("saved");
    assert_eq!(kept.provider, "SampleCine");
}

#[test]
fn without_a_saved_home_rows_show_as_they_arrive_and_the_answer_completes_them() {
    let bridge = TestBridge::new("rows_arrive");
    let ui = &bridge.ui;
    ui.set_selected_provider("SampleCine".into());
    ui.set_starting(true);
    show_arrived_rows(
        &bridge.ctx,
        ui,
        answer(vec![shelf("Popular", &["one"])], &[]),
    );
    assert!(!ui.get_starting());
    assert!(
        ui.global::<HomePreview>().get_loading(),
        "the banner starts"
    );
    let model = ui.get_home_shelves();
    show_arrived_rows(&bridge.ctx, ui, answer(vec![shelf("New", &["two"])], &[]));
    assert_eq!(shelf_titles(ui), ["Popular", "New"]);
    show_picture(ui, 0);
    let preview = bridge.ctx.session.borrow().home_preview.candidates.len();
    let shelves = vec![
        shelf("Popular", &["one"]),
        shelf("New", &["two"]),
        shelf("Old", &["three"]),
    ];
    show_home(&bridge.ctx, ui, &answer(shelves, &["Broken"]));
    assert_eq!(shelf_titles(ui), ["Popular", "New", "Old"]);
    assert!(ui.get_home_shelves() == model, "the shelves were replaced");
    assert_eq!(picture_width(ui, 0), 200);
    let session = bridge.ctx.session.borrow();
    assert_eq!(session.home_preview.candidates.len(), preview, "one banner");
    assert_eq!(session.unfinished_home, None);
}

#[test]
fn the_first_rows_of_another_provider_replace_the_home_on_screen() {
    let bridge = saved_home_on_screen("rows_replace");
    let mut rows = answer(vec![shelf("Other", &["six"])], &[]);
    rows.provider = "AnotherCine".to_owned();
    show_arrived_rows(&bridge.ctx, &bridge.ui, rows);
    assert_eq!(shelf_titles(&bridge.ui), ["Other"]);
}

#[test]
fn only_shelves_near_the_viewport_have_tiles() {
    let bridge = TestBridge::new("shelves_near_viewport");
    let ui = &bridge.ui;
    ui.set_selected_provider("SampleCine".into());
    let rows = |from: usize, to: usize| -> Vec<HomeShelf> {
        let names = (from..to).map(|index| index.to_string());
        names.map(|name| shelf(&name, &["one"])).collect()
    };
    let built = || {
        let scroll = ui.global::<HomeScroll>();
        (scroll.get_first_built(), scroll.get_end_built())
    };
    show_arrived_rows(&bridge.ctx, ui, answer(rows(0, 1), &[]));
    assert_eq!(built(), (0, 1));
    // Rows that arrive without any scrolling get tiles too.
    show_arrived_rows(&bridge.ctx, ui, answer(rows(1, 20), &[]));
    let (first, end) = built();
    assert_eq!(first, 0);
    assert!((3..=6).contains(&end), "of 20 shelves {end} have tiles");
    wire_viewport_events(&bridge.ctx, ui);
    let events = ui.global::<crate::ViewportEvents>();
    events.invoke_home(-4_000.0, 800.0);
    let (first, end) = built();
    assert!(first > 5 && end < 16, "{first}..{end}");
    assert!((3..=8).contains(&(end - first)), "{first}..{end}");
}
