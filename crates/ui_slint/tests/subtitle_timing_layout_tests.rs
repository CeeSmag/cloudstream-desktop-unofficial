//! The player's Subtitles panel and its Timing panel at a small and a large window: both stay
//! inside the window, and the Timing row shows only while subtitles are on.
//!
//! Headless software renderer; one test per process because Slint's platform is set once. With
//! `CS_SCREENSHOT_DIR` set, every picture is written there.

use std::path::Path;
use std::rc::Rc;
use std::time::{Duration, Instant};

use slint::platform::software_renderer::{MinimalSoftwareWindow, RepaintBufferType};
use slint::platform::{Platform, WindowAdapter};
use slint::{ComponentHandle, ModelRc, PhysicalSize, PlatformError, Rgb8Pixel, VecModel};
use ui_slint::{CloudStream, SubtitleTiming, TrackChoice};

/// Longest wait for animations to settle.
const SETTLE_LIMIT: Duration = Duration::from_secs(2);
/// Rows at the window's bottom no panel may reach.
const BOTTOM_ROWS: usize = 12;
const SUBTITLES: i32 = 2;
const TIMING: i32 = 4;

struct HeadlessPlatform(Rc<MinimalSoftwareWindow>);

impl Platform for HeadlessPlatform {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, PlatformError> {
        Ok(self.0.clone())
    }
}

type Picture = Vec<Rgb8Pixel>;

struct Screen {
    ui: CloudStream,
    window: Rc<MinimalSoftwareWindow>,
}

impl Screen {
    fn render(&self) -> Picture {
        slint::platform::update_timers_and_animations();
        self.window.request_redraw();
        let PhysicalSize { width, height, .. } = self.window.size();
        let mut pixels = vec![Rgb8Pixel::new(0, 0, 0); (width * height) as usize];
        self.window.draw_if_needed(|renderer| {
            renderer.render(&mut pixels, width as usize);
        });
        pixels
    }

    /// The player with `panel` open, once two pictures in a row are the same.
    fn with_panel(&self, panel: i32, name: &str) -> Picture {
        self.ui.set_player_open_panel(panel);
        let started = Instant::now();
        let mut last = self.render();
        while started.elapsed() < SETTLE_LIMIT {
            std::thread::sleep(Duration::from_millis(40));
            let next = self.render();
            if next == last {
                break;
            }
            last = next;
        }
        self.save(&last, name);
        last
    }

    fn save(&self, picture: &Picture, name: &str) {
        let Ok(dir) = std::env::var("CS_SCREENSHOT_DIR") else {
            return;
        };
        let PhysicalSize { width, height, .. } = self.window.size();
        let mut bytes = format!("P6\n{width} {height}\n255\n").into_bytes();
        for pixel in picture {
            bytes.extend([pixel.r, pixel.g, pixel.b]);
        }
        let _ = std::fs::create_dir_all(&dir);
        let _ = std::fs::write(
            Path::new(&dir).join(format!("{name}_{width}x{height}.ppm")),
            bytes,
        );
    }
}

fn tracks(selected: i32) -> ModelRc<TrackChoice> {
    let labels = ["Off", "English 1", "English 2", "Arabic", "French"];
    let choices = (-1..).zip(labels).map(|(id, label)| TrackChoice {
        label: label.into(),
        id,
        flag: if id == -1 { "" } else { "EN" }.into(),
        selected: id == selected,
    });
    ModelRc::new(VecModel::from(choices.collect::<Vec<_>>()))
}

fn move_to(ui: &CloudStream, value: &str, ms: &str) {
    let timing = ui.global::<SubtitleTiming>();
    timing.set_available(true);
    timing.set_moved(ms != "0");
    timing.set_value(value.into());
    timing.set_sentence(format!("Subtitles {value}").into());
    timing.set_ms_text(ms.into());
}

fn check_at(screen: &Screen, width: u32, height: u32) {
    screen.window.set_size(PhysicalSize::new(width, height));
    let ui = &screen.ui;
    move_to(ui, "58 min 59.999 s earlier", "-3539999");
    let closed = screen.with_panel(0, "player");
    let subtitles = screen.with_panel(SUBTITLES, "subtitles");
    let longest = screen.with_panel(TIMING, "timing_longest");
    let bottom = closed.len() - BOTTOM_ROWS * width as usize;
    for (name, picture) in [("Subtitles", &subtitles), ("Timing", &longest)] {
        assert!(*picture != closed, "{name} opened");
        assert!(
            picture.get(bottom..) == closed.get(bottom..),
            "{name} ends inside a {width}x{height} window"
        );
    }
    move_to(ui, "300 ms later", "300");
    let later = screen.with_panel(TIMING, "timing");
    assert!(later != longest, "the panel follows the delay");
    ui.global::<SubtitleTiming>().set_available(false);
    let without = screen.with_panel(SUBTITLES, "subtitles_off");
    assert!(without != subtitles, "no Timing row without subtitles");
}

#[test]
fn the_subtitle_panels_fit_small_and_large_windows() {
    let window = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
    window.set_size(PhysicalSize::new(1280, 800));
    slint::platform::set_platform(Box::new(HeadlessPlatform(window.clone()))).expect("headless");
    let ui = CloudStream::new().expect("app window");
    ui.set_starting(false);
    ui.set_player_title("Example Show · Episode 1".into());
    ui.set_subtitle_tracks(tracks(0));
    ui.set_paused(true);
    ui.set_player_open(true);
    let screen = Screen { ui, window };
    for (width, height) in [(760, 560), (1920, 1080)] {
        check_at(&screen, width, height);
    }
}
