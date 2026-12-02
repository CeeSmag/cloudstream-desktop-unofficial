//! Headless render test for Home's three empty states:
//! 1. No plugins installed ("Welcome to CloudStream").
//! 2. Search-only plugins installed (`has-installed-providers == true`, `providers == []`).
//! 3. Homepage provider selected with no shelves returned.
//!
//! One test per binary because Slint's software platform is installed once per process.

use std::rc::Rc;

use slint::platform::software_renderer::{MinimalSoftwareWindow, RepaintBufferType};
use slint::platform::{Platform, WindowAdapter};
use slint::{ModelRc, PhysicalSize, PlatformError, Rgb8Pixel, SharedString, VecModel};
use ui_slint::{CloudStream, HomeLayout, ShelfSection};

const WIDTH: u32 = 1280;
const HEIGHT: u32 = 800;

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

fn assert_non_blank(frame: &[Rgb8Pixel], label: &str) {
    let first = frame.first().copied().unwrap_or(Rgb8Pixel::new(0, 0, 0));
    let distinct = frame.iter().filter(|px| **px != first).count();
    assert!(
        distinct > 2_000,
        "Home empty state '{label}' rendered nearly blank ({distinct} pixels)"
    );
}

#[test]
fn home_empty_states_render_distinct_non_blank_screens() {
    let window = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
    window.set_size(PhysicalSize::new(WIDTH, HEIGHT));
    slint::platform::set_platform(Box::new(HeadlessPlatform(window.clone()))).expect("platform");

    let ui = CloudStream::new().expect("window");
    ui.set_starting(false);
    ui.set_tab(0);
    ui.set_home_layout(HomeLayout::Shelves);
    ui.set_home_loading(false);
    ui.set_home_shelves(ModelRc::new(VecModel::from(Vec::<ShelfSection>::new())));

    // 1. No plugins installed.
    ui.set_has_installed_providers(false);
    ui.set_providers(ModelRc::new(VecModel::from(Vec::<SharedString>::new())));
    ui.set_selected_provider("".into());
    let welcome = render(&window);
    assert_non_blank(&welcome, "welcome");

    // 2. Search-only plugins installed (no has_main_page == true providers).
    ui.set_has_installed_providers(true);
    let search_only = render(&window);
    assert_non_blank(&search_only, "search-only");
    assert_ne!(
        welcome, search_only,
        "search-only Home state must differ visually from first-run Welcome screen"
    );

    // 3. Homepage provider selected, returned empty shelves.
    ui.set_providers(ModelRc::new(VecModel::from(vec![SharedString::from(
        "SampleCine",
    )])));
    ui.set_selected_provider("SampleCine".into());
    let empty_provider = render(&window);
    assert_non_blank(&empty_provider, "empty-provider");
    assert_ne!(
        search_only, empty_provider,
        "empty homepage provider state must differ visually from search-only state"
    );
}
