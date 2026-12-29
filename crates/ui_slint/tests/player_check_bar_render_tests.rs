//! The bar about a site's check is for the pages of the app. Over a video it is never drawn: on
//! Windows the video lies behind the window, so a bar "under" the player shows through it, and
//! nobody could even close it there. The player has a button of its own for checks that wait.
//!
//! Headless software renderer with a clock that stands still, so every frame can be compared; one
//! test per process because Slint's platform is set once.

use std::rc::Rc;
use std::time::Duration;

use slint::platform::software_renderer::{MinimalSoftwareWindow, RepaintBufferType};
use slint::platform::{Platform, WindowAdapter};
use slint::{ComponentHandle, PhysicalSize, PlatformError, Rgb8Pixel};
use ui_slint::{CloudStream, CloudflareBannerPhase, CloudflareBannerState, DirectVideo};

const WIDTH: u32 = 1280;
const HEIGHT: u32 = 800;

/// Every state in which the bar shows on the pages, and whether checks have windows of their own.
/// A check on the card (no window of its own) has no bar.
const BAR_STATES: [(CloudflareBannerPhase, bool); 6] = [
    (CloudflareBannerPhase::NeedsPermission, false),
    (CloudflareBannerPhase::NeedsInput, false),
    (CloudflareBannerPhase::Verifying, false),
    (CloudflareBannerPhase::Verified, false),
    (CloudflareBannerPhase::Failed, false),
    (CloudflareBannerPhase::OnCard, true),
];

/// What the player may be doing; each is switched on and off again.
type PlayerState = (&'static str, fn(&CloudStream, bool));
const PLAYER_STATES: [PlayerState; 7] = [
    ("playing", |_, _| {}),
    ("paused", |ui, on| ui.set_paused(on)),
    ("loading", |ui, on| {
        ui.set_player_waiting(if on { "Loading stream…" } else { "" }.into());
    }),
    ("controls hidden", |ui, on| {
        ui.set_player_chrome_visible(!on);
    }),
    ("full screen", |ui, on| ui.set_fullscreen(on)),
    ("live channel", |ui, on| ui.set_player_live(on)),
    ("sound only", |ui, on| ui.set_player_audio_only(on)),
];

struct HeadlessPlatform(Rc<MinimalSoftwareWindow>);

impl Platform for HeadlessPlatform {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, PlatformError> {
        Ok(self.0.clone())
    }
    fn duration_since_start(&self) -> Duration {
        Duration::from_secs(1)
    }
}

struct Screen {
    window: Rc<MinimalSoftwareWindow>,
    ui: CloudStream,
}

impl Screen {
    fn new() -> Result<Self, String> {
        let window = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
        let platform = HeadlessPlatform(window.clone());
        slint::platform::set_platform(Box::new(platform)).map_err(|error| format!("{error:?}"))?;
        window.set_size(PhysicalSize::new(WIDTH, HEIGHT));
        let ui = CloudStream::new().map_err(|error| error.to_string())?;
        ui.set_starting(false);
        ui.show().map_err(|error| error.to_string())?;
        Ok(Self { window, ui })
    }

    fn frame(&self) -> Vec<Rgb8Pixel> {
        slint::platform::update_timers_and_animations();
        self.window.request_redraw();
        let mut buffer = vec![Rgb8Pixel::new(0, 0, 0); (WIDTH * HEIGHT) as usize];
        self.window.draw_if_needed(|renderer| {
            renderer.render(&mut buffer, WIDTH as usize);
        });
        buffer
    }

    /// The bar's states that change the picture, compared with no check at all.
    fn bars_seen(&self) -> Vec<(CloudflareBannerPhase, bool)> {
        let banner = self.ui.global::<CloudflareBannerState>();
        banner.set_phase(CloudflareBannerPhase::Hidden);
        let without = self.frame();
        let mut seen = Vec::new();
        for (phase, in_window) in BAR_STATES {
            banner.set_in_window(in_window);
            banner.set_phase(phase);
            if self.frame() != without {
                seen.push((phase, in_window));
            }
        }
        banner.set_phase(CloudflareBannerPhase::Hidden);
        banner.set_in_window(false);
        assert!(self.frame() == without, "the bar goes without a trace");
        seen
    }

    /// Opens or closes the player, with the video behind the window as on Windows.
    fn set_player(&self, open: bool) {
        self.ui.set_player_open(open);
        self.ui.global::<DirectVideo>().set_shown(open);
    }
}

#[test]
fn the_bar_about_a_check_is_on_the_pages_and_never_in_the_player() {
    let screen = Screen::new().expect("headless window");
    let ui = &screen.ui;
    let banner = ui.global::<CloudflareBannerState>();
    banner.set_host("site.test".into());
    banner.set_message("the check was not passed in time".into());
    banner.set_can_retry(true);
    banner.set_waiting_count(3);
    assert_eq!(screen.bars_seen(), BAR_STATES, "on a page");

    for (name, switch) in PLAYER_STATES {
        screen.set_player(true);
        switch(ui, true);
        assert_eq!(screen.bars_seen(), [], "in the player, {name}");
        switch(ui, false);
        screen.set_player(false);
    }
    assert_eq!(screen.bars_seen(), BAR_STATES, "on a page after the player");
}

/// News about the app waits for the end of the video; what the video has to say does not.
#[test]
fn news_about_the_app_is_drawn_after_the_video() {
    let screen = Screen::new().expect("headless window");
    let ui = &screen.ui;
    screen.set_player(true);
    let player = screen.frame();
    ui.set_app_notice("Added 2 repositories from plugins".into());
    assert!(screen.frame() == player);
    ui.set_notice("Refresh failed: offline".into());
    assert!(screen.frame() != player);
    ui.set_notice("".into());
    screen.set_player(false);
    let news = screen.frame();
    ui.set_app_notice("".into());
    assert!(screen.frame() != news);
}

/// The very first picture of the player has no bar, and the first one after it has it again.
#[test]
fn the_bar_goes_and_comes_with_the_player_at_once() {
    let screen = Screen::new().expect("headless window");
    let banner = screen.ui.global::<CloudflareBannerState>();
    screen.set_player(true);
    let player = screen.frame();
    screen.set_player(false);
    let page = screen.frame();

    banner.set_host("site.test".into());
    banner.set_phase(CloudflareBannerPhase::NeedsInput);
    let page_with_bar = screen.frame();
    assert!(page_with_bar != page);
    screen.set_player(true);
    assert!(screen.frame() == player, "opening");
    screen.set_player(false);
    assert!(screen.frame() == page_with_bar, "leaving");
}
