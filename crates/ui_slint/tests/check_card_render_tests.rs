//! A site's check that waits for the viewer keeps nothing in the app moving. The site's page covers
//! the middle of the card, so a turning ring there was never seen, but it redrew the whole window at
//! the screen's full speed for as long as the card was open.
//!
//! Headless software renderer; one test per process because Slint's platform is set once.

use std::rc::Rc;
use std::time::Duration;

use slint::platform::software_renderer::{MinimalSoftwareWindow, RepaintBufferType};
use slint::platform::{Platform, WindowAdapter};
use slint::{ComponentHandle, PhysicalSize, PlatformError, Rgb8Pixel};
use ui_slint::{CloudStream, CloudflareBannerPhase, CloudflareBannerState};

const WIDTH: u32 = 1280;
const HEIGHT: u32 = 800;

struct HeadlessPlatform(Rc<MinimalSoftwareWindow>);

impl Platform for HeadlessPlatform {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, PlatformError> {
        Ok(self.0.clone())
    }
}

/// True when something on screen still moves once what the change set in motion has come to rest.
fn keeps_moving(window: &MinimalSoftwareWindow) -> bool {
    let mut buffer = vec![Rgb8Pixel::new(0, 0, 0); (WIDTH * HEIGHT) as usize];
    for _ in 0..20 {
        std::thread::sleep(Duration::from_millis(50));
        slint::platform::update_timers_and_animations();
        window.request_redraw();
        window.draw_if_needed(|renderer| {
            renderer.render(&mut buffer, WIDTH as usize);
        });
        if !window.has_active_animations() {
            return false;
        }
    }
    true
}

#[test]
fn a_check_that_waits_for_the_viewer_moves_nothing() {
    let window = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
    slint::platform::set_platform(Box::new(HeadlessPlatform(window.clone()))).expect("platform");
    window.set_size(PhysicalSize::new(WIDTH, HEIGHT));
    let ui = CloudStream::new().expect("window");
    ui.set_starting(false);
    ui.show().expect("show");
    assert!(!keeps_moving(&window), "Home at rest");

    let banner = ui.global::<CloudflareBannerState>();
    banner.set_host("site.test".into());
    banner.set_phase(CloudflareBannerPhase::Verifying);
    assert!(keeps_moving(&window), "the ring of a check under way turns");

    banner.set_phase(CloudflareBannerPhase::OnCard);
    banner.set_needs_input(true);
    assert!(!keeps_moving(&window), "the card on the app's window");
    banner.set_in_window(true);
    assert!(!keeps_moving(&window), "a check in a window of its own");
}
