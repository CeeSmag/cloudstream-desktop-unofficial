use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use slint::{Rgba8Pixel, SharedPixelBuffer, VecModel};

use super::*;

/// A 1x1 picture whose colour says which row and generation it was loaded for.
fn tagged_pixels(row: u8, generation: u8) -> Pixels {
    StoredPixels::Rgba8(SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(
        &[generation, row, 7, 255],
        1,
        1,
    ))
}

fn address(row: usize, generation: usize) -> String {
    format!("https://img.test/{row}-{generation}.png")
}

fn plugin_row(url: &str) -> AvailablePlugin {
    AvailablePlugin {
        name: "ExampleTube".into(),
        icon_url: url.into(),
        ..AvailablePlugin::default()
    }
}

/// The (row, generation) a shown icon was loaded for, read back from its pixel.
fn shown_tag(row: &AvailablePlugin) -> Option<(u8, u8)> {
    if !row.has_icon {
        return None;
    }
    let pixels = row.icon.to_rgba8()?;
    pixels.as_slice().first().map(|pixel| (pixel.g, pixel.r))
}

#[test]
fn apply_row_shows_the_icon_of_an_unchanged_row() {
    let model = ModelRc::new(VecModel::from(vec![plugin_row(&address(0, 0))]));
    assert!(apply_row(&model, 0, &address(0, 0), &tagged_pixels(0, 0)));
    let row = model.row_data(0).expect("row");
    assert_eq!(shown_tag(&row), Some((0, 0)));
}

#[test]
fn apply_row_answer_for_a_replaced_row_is_skipped() {
    // The list asked for row 0's icon, then a search rebuilt it with another plugin before the
    // picture arrived: the late picture must not land on the new plugin.
    let model = ModelRc::new(VecModel::from(vec![plugin_row(&address(0, 0))]));
    model.set_row_data(0, plugin_row(&address(0, 1)));
    assert!(!apply_row(&model, 0, &address(0, 0), &tagged_pixels(0, 0)));
    let row = model.row_data(0).expect("row");
    assert!(!row.has_icon);
    assert!(apply_row(&model, 0, &address(0, 1), &tagged_pixels(0, 1)));
    assert_eq!(shown_tag(&model.row_data(0).expect("row")), Some((0, 1)));
}

#[test]
fn apply_row_row_without_icon_or_gone_is_skipped() {
    let model = ModelRc::new(VecModel::from(vec![plugin_row("")]));
    assert!(!apply_row(&model, 0, "", &tagged_pixels(0, 0)));
    assert!(!apply_row(&model, 3, &address(3, 0), &tagged_pixels(3, 0)));
}

#[test]
fn is_same_icon_needs_the_same_non_empty_address() {
    assert!(is_same_icon("https://a/1.png", "https://a/1.png"));
    assert!(!is_same_icon("https://a/2.png", "https://a/1.png"));
    assert!(!is_same_icon("", ""));
}

#[test]
fn store_key_keeps_icons_apart_from_posters() {
    assert_eq!(
        store_key("https://a/1.png"),
        AssetKey::new("https://a/1.png", ArtworkSize::Icon)
    );
    assert_ne!(
        store_key("https://a/1.png"),
        AssetKey::new("https://a/1.png", ArtworkSize::Tile)
    );
}

const ROWS: usize = 24;
const GENERATIONS: usize = 6;
const WORKERS: usize = 4;

/// Every answer for every row and generation, in an order that differs per worker.
fn answers_for(worker: usize) -> Vec<(usize, usize)> {
    let mut answers: Vec<(usize, usize)> = (0..ROWS)
        .flat_map(|row| (0..GENERATIONS).map(move |generation| (row, generation)))
        .collect();
    let stride = 7 + 2 * worker;
    let len = answers.len();
    answers.sort_by_key(|(row, generation)| (row * GENERATIONS + generation) * stride % len);
    answers
}

/// One icon answer: row, generation, picture.
type Answer = (usize, usize, Pixels);

/// Icon answers coming from the loader's worker threads, in an order of their own.
fn spawn_answers() -> (mpsc::Receiver<Answer>, Vec<thread::JoinHandle<()>>) {
    let (sender, answers) = mpsc::channel();
    let workers = (0..WORKERS)
        .map(|worker| {
            let sender = sender.clone();
            thread::spawn(move || {
                for (row, generation) in answers_for(worker) {
                    let tag = tagged_pixels(row as u8, generation as u8);
                    let _ = sender.send((row, generation, tag));
                }
            })
        })
        .collect();
    (answers, workers)
}

/// Every fifth answer the list is rebuilt: one row now shows the plugin's next generation.
fn rebuild_one_row(model: &ModelRc<AvailablePlugin>, current: &mut [usize], received: usize) {
    if !received.is_multiple_of(5) {
        return;
    }
    let rebuilt = received / 5 % ROWS;
    let next = (current[rebuilt] + 1).min(GENERATIONS - 1);
    current[rebuilt] = next;
    model.set_row_data(rebuilt, plugin_row(&address(rebuilt, next)));
}

/// One round: answers race the rebuilds; returns how many answers arrived.
fn run_round(model: &ModelRc<AvailablePlugin>, current: &mut [usize]) -> usize {
    let (answers, workers) = spawn_answers();
    let mut received = 0_usize;
    while let Ok((row, generation, pixels)) = answers.recv_timeout(Duration::from_secs(2)) {
        received += 1;
        rebuild_one_row(model, current, received);
        let shown = apply_row(model, row, &address(row, generation), &pixels);
        assert_eq!(
            shown,
            current[row] == generation,
            "row {row} gen {generation}"
        );
    }
    for worker in workers {
        worker.join().expect("worker finished");
    }
    received
}

#[test]
fn apply_row_answers_racing_list_rebuilds_land_only_on_their_own_row() {
    for _round in 0..20 {
        let rows: Vec<_> = (0..ROWS).map(|row| plugin_row(&address(row, 0))).collect();
        let model = ModelRc::new(VecModel::from(rows));
        let mut current = [0_usize; ROWS];
        let received = run_round(&model, &mut current);
        assert_eq!(
            received,
            ROWS * GENERATIONS * WORKERS,
            "every answer arrived"
        );
        for (row, generation) in current.iter().enumerate() {
            let shown = model.row_data(row).expect("row");
            if let Some(tag) = shown_tag(&shown) {
                assert_eq!(
                    tag,
                    (row as u8, *generation as u8),
                    "row {row} shows a stale icon"
                );
            }
        }
    }
}
