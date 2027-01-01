//! A site's check that waits for the viewer keeps nothing in the app moving. The site's page covers
//! the middle of the card, so a turning ring there was never seen, but it redrew the whole window at
//! the screen's full speed for as long as the card was open. Where the app draws the page itself, it
//! lies in that place and the viewer can use it.
//!
//! Headless software renderer; one test per process because Slint's platform is set once.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use slint::platform::software_renderer::{MinimalSoftwareWindow, RepaintBufferType};
use slint::platform::{Platform, PointerEventButton, WindowAdapter, WindowEvent};
use slint::{
    ComponentHandle, Image, LogicalPosition, PhysicalSize, PlatformError, Rgb8Pixel,
    SharedPixelBuffer,
};
use ui_slint::{
    CheckCardState, CheckPointer, CloudStream, CloudflareBannerPhase, CloudflareBannerState,
};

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
    the_viewer_uses_the_drawn_page(&window, &ui);
    banner.set_in_window(true);
    assert!(!keeps_moving(&window), "a check in a window of its own");
}

/// The page lies in the middle of the card, pixel for pixel, and hears the pointer and the keys.
fn the_viewer_uses_the_drawn_page(window: &MinimalSoftwareWindow, ui: &CloudStream) {
    let card = ui.global::<CheckCardState>();
    let colour = Rgb8Pixel::new(250, 20, 130);
    let mut page = SharedPixelBuffer::<Rgb8Pixel>::new(420, 400);
    page.make_mut_slice().fill(colour);
    card.set_page(Image::from_rgb8(page));
    card.set_page_shown(true);
    assert!(!keeps_moving(window), "a drawn page at rest");

    let mut buffer = vec![Rgb8Pixel::new(0, 0, 0); (WIDTH * HEIGHT) as usize];
    window.request_redraw();
    window.draw_if_needed(|renderer| {
        renderer.render(&mut buffer, WIDTH as usize);
    });
    let pixels = buffer.iter().enumerate();
    let of_page = pixels.filter(|(_, pixel)| **pixel == colour);
    let spots: Vec<usize> = of_page.map(|(spot, _)| spot).collect();
    assert_eq!(spots.len(), 420 * 400, "the page is drawn as it is");
    let first = spots.first().copied().unwrap_or_default();
    let (left, top) = (first % WIDTH as usize, first / WIDTH as usize);
    assert_eq!((left, top), (1280 - 24 - 8 - 420, 800 - 24 - 8 - 400));

    let heard = Rc::new(RefCell::new(Vec::new()));
    let hears = Rc::clone(&heard);
    card.on_pointer(move |kind, x, y| hears.borrow_mut().push((kind, x, y)));
    let typed = Rc::new(RefCell::new(String::new()));
    let hears = Rc::clone(&typed);
    card.on_key(move |text, _, is_down| {
        if is_down {
            hears.borrow_mut().push_str(&text);
        }
    });
    let position = LogicalPosition::new(left as f32 + 105.0, top as f32 + 200.0);
    let button = PointerEventButton::Left;
    window.dispatch_event(WindowEvent::PointerMoved { position });
    window.dispatch_event(WindowEvent::PointerPressed { position, button });
    window.dispatch_event(WindowEvent::PointerReleased { position, button });
    for kind in [CheckPointer::Press, CheckPointer::Release] {
        let times = heard
            .borrow()
            .iter()
            .filter(|(heard, x, y)| {
                *heard == kind && (x - 0.25).abs() < 0.001 && (y - 0.5).abs() < 0.001
            })
            .count();
        assert_eq!(times, 1, "{kind:?}: {:?}", heard.borrow());
    }
    window.dispatch_event(WindowEvent::KeyPressed { text: "a".into() });
    slint::platform::update_timers_and_animations();
    assert_eq!(*typed.borrow(), "a");
    assert!(card.get_page_has_keyboard());
    window.dispatch_event(WindowEvent::PointerExited);
    assert!(heard
        .borrow()
        .iter()
        .any(|(kind, ..)| *kind == CheckPointer::Leave));
}
