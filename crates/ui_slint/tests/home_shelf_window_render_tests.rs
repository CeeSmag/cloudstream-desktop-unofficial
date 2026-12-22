//! Home gives tiles only to the shelves near the viewport; the others keep their place empty, so
//! nothing moves when they get theirs, and the remote can still reach them.
//!
//! Headless software renderer; one test per process because Slint's platform is set once.

use std::rc::Rc;
use std::time::{Duration, Instant};

use slint::platform::software_renderer::{MinimalSoftwareWindow, RepaintBufferType};
use slint::platform::{Platform, WindowAdapter};
use slint::{
    ComponentHandle, Image, ModelRc, PhysicalSize, PlatformError, Rgb8Pixel, SharedPixelBuffer,
    VecModel,
};
use ui_slint::home_scroll::wire_home_scroll;
use ui_slint::{CloudStream, HomeScroll, PosterItem, ShelfSection};

const WIDTH: u32 = 1280;
const HEIGHT: u32 = 800;
const POSTERS_PER_ROW: usize = 10;
const SHELVES: usize = 20;
/// Longest wait for the 220 ms scroll animation to settle.
const SETTLE_LIMIT: Duration = Duration::from_secs(2);

struct HeadlessPlatform(Rc<MinimalSoftwareWindow>);

impl Platform for HeadlessPlatform {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, PlatformError> {
        Ok(self.0.clone())
    }
}

fn render(window: &MinimalSoftwareWindow) -> Vec<Rgb8Pixel> {
    slint::platform::update_timers_and_animations();
    window.request_redraw();
    let mut buffer = vec![Rgb8Pixel::new(0, 0, 0); (WIDTH * HEIGHT) as usize];
    window.draw_if_needed(|renderer| {
        renderer.render(&mut buffer, WIDTH as usize);
    });
    buffer
}

fn artwork(seed: usize) -> Image {
    let mut buf = SharedPixelBuffer::<Rgb8Pixel>::new(32, 48);
    let shade = ((seed * 37) % 200) as u8;
    for (idx, px) in buf.make_mut_slice().iter_mut().enumerate() {
        let y = (idx / 32) as u8;
        *px = Rgb8Pixel::new(shade, 255 - shade, y.saturating_mul(4));
    }
    Image::from_rgb8(buf)
}

fn posters(row: usize) -> ModelRc<PosterItem> {
    let items = (0..POSTERS_PER_ROW)
        .map(|i| PosterItem {
            title: format!("Title {row}-{i}").into(),
            subtitle: "2024 · Movie".into(),
            media_key: format!("{row}-{i}").into(),
            image: artwork(row * POSTERS_PER_ROW + i),
            ..PosterItem::default()
        })
        .collect::<Vec<_>>();
    ModelRc::new(VecModel::from(items))
}

/// Renders until two frames in a row are the same (animations done) or the limit passes.
fn render_settled(window: &MinimalSoftwareWindow) -> Vec<Rgb8Pixel> {
    let started = Instant::now();
    let mut previous = render(window);
    loop {
        std::thread::sleep(Duration::from_millis(20));
        let frame = render(window);
        if frame == previous || started.elapsed() > SETTLE_LIMIT {
            return frame;
        }
        previous = frame;
    }
}

#[test]
fn shelves_without_tiles_keep_their_place_and_stay_reachable() {
    let window = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
    window.set_size(PhysicalSize::new(WIDTH, HEIGHT));
    slint::platform::set_platform(Box::new(HeadlessPlatform(window.clone()))).expect("platform");
    let ui = CloudStream::new().expect("window");
    wire_home_scroll(&ui);
    ui.set_starting(false);
    ui.set_grid_columns(6);
    let shelves = (0..SHELVES).map(|shelf| ShelfSection {
        title: format!("Shelf {shelf}").into(),
        items: posters(shelf),
    });
    ui.set_home_shelves(ModelRc::new(VecModel::from(shelves.collect::<Vec<_>>())));
    ui.show().expect("shown");
    let scroll = ui.global::<HomeScroll>();
    scroll.set_end_built(20);
    let all_built = render_settled(&window);

    scroll.set_end_built(1);
    let one_built = render_settled(&window);
    assert!(one_built != all_built, "shelf 1 is on screen without tiles");
    // Up to the second heading both look the same: no shelf moved.
    let above = (WIDTH * 400) as usize;
    assert!(one_built[..above] == all_built[..above], "shelves moved");
    scroll.set_end_built(20);
    assert!(render_settled(&window) == all_built, "tiles came back");

    // The remote jumps to a shelf that has no tiles: Home scrolls to it.
    scroll.set_end_built(3);
    ui.set_focus_visible(true);
    ui.set_focus_row(12);
    render_settled(&window);
    let place = scroll.get_page_y();
    assert!((-5_000.0..-3_000.0).contains(&place), "{place}");
}
