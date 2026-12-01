//! The title page's notice that sources that can't skip ahead are off: drawn in the opening card
//! only while sources are being found and the setting is off, never otherwise.
//!
//! Headless software renderer; one test per process because Slint's platform is set once.

use std::rc::Rc;
use std::time::{Duration, Instant};

use slint::platform::software_renderer::{MinimalSoftwareWindow, RepaintBufferType};
use slint::platform::{Platform, WindowAdapter};
use slint::{ComponentHandle, PhysicalSize, PlatformError, Rgb8Pixel};
use ui_slint::{CloudStream, SkipAheadSources};

const WIDTH: u32 = 1280;
const HEIGHT: u32 = 800;
/// Longest wait for animations to settle.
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

/// Renders until two frames in a row are the same (animations finished).
fn render_settled(window: &MinimalSoftwareWindow) -> Vec<Rgb8Pixel> {
    let started = Instant::now();
    let mut last = render(window);
    while started.elapsed() < SETTLE_LIMIT {
        std::thread::sleep(Duration::from_millis(30));
        let next = render(window);
        if next == last {
            return next;
        }
        last = next;
    }
    last
}

/// The title page with sources being found or not, the setting on or off.
fn frame(
    ui: &CloudStream,
    window: &MinimalSoftwareWindow,
    opening: bool,
    allowed: bool,
) -> Vec<Rgb8Pixel> {
    ui.set_open_busy(opening);
    ui.global::<SkipAheadSources>().set_allowed(allowed);
    render_settled(window)
}

#[test]
fn the_notice_shows_only_while_sources_are_found_with_the_setting_off() {
    let window = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
    window.set_size(PhysicalSize::new(WIDTH, HEIGHT));
    slint::platform::set_platform(Box::new(HeadlessPlatform(window.clone()))).expect("headless");
    let ui = CloudStream::new().expect("app window");
    ui.set_starting(false);
    ui.set_details_title("Example Film".into());
    ui.set_open_title("Finding sources…".into());

    let opening_on = frame(&ui, &window, true, true);
    let opening_off = frame(&ui, &window, true, false);
    assert!(
        opening_on != opening_off,
        "the notice is drawn while sources are found and the setting is off"
    );
    let idle_off = frame(&ui, &window, false, false);
    let idle_on = frame(&ui, &window, false, true);
    assert!(
        idle_off == idle_on,
        "no notice when nothing is being opened"
    );
}
