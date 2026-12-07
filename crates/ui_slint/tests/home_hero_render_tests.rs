//! Headless render tests for the reworked Home Featured Hero Carousel and top-right provider
//! action pill (`[Provider | Settings | Refresh | Search]`), plus Search provider-scope badge.
//!
//! One test per binary because Slint's software platform is installed once per process.

use std::rc::Rc;

use slint::platform::software_renderer::{MinimalSoftwareWindow, RepaintBufferType};
use slint::platform::{Platform, WindowAdapter, WindowEvent};
use slint::{
    ComponentHandle, Image, LogicalPosition, ModelRc, PhysicalSize, PlatformError, Rgb8Pixel,
    SharedPixelBuffer, SharedString, VecModel,
};
use ui_slint::{CloudStream, HomeActions, HomeLayout, HomePreview, PosterItem, SearchScope};

const WIDTH: u32 = 1280;
const HEIGHT: u32 = 800;

struct HeadlessPlatform(Rc<MinimalSoftwareWindow>);

impl Platform for HeadlessPlatform {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, PlatformError> {
        Ok(self.0.clone())
    }
}

fn render(window: &MinimalSoftwareWindow, width: u32, height: u32) -> Vec<Rgb8Pixel> {
    window.set_size(PhysicalSize::new(width, height));
    slint::platform::update_timers_and_animations();
    window.request_redraw();
    let mut buffer = vec![Rgb8Pixel::new(0, 0, 0); (width * height) as usize];
    window.draw_if_needed(|renderer| {
        renderer.render(&mut buffer, width as usize);
    });
    buffer
}

fn gradient_image(width: u32, height: u32, base: (u8, u8, u8)) -> Image {
    let mut buf = SharedPixelBuffer::<Rgb8Pixel>::new(width, height);
    for (idx, px) in buf.make_mut_slice().iter_mut().enumerate() {
        let x = (idx as u32 % width) as u8;
        let y = (idx as u32 / width) as u8;
        px.r = base.0.wrapping_add(x / 4);
        px.g = base.1.wrapping_add(y / 4);
        px.b = base.2;
    }
    Image::from_rgb8(buf)
}

fn assert_non_blank(frame: &[Rgb8Pixel], label: &str) {
    let first = frame.first().copied().unwrap_or(Rgb8Pixel::new(0, 0, 0));
    let distinct = frame.iter().filter(|px| **px != first).count();
    assert!(
        distinct > 2_000,
        "screen '{label}' rendered nearly blank ({distinct} pixels)"
    );
}

fn populate_featured_hero(ui: &CloudStream) {
    ui.set_starting(false);
    ui.set_tab(0);
    ui.set_home_layout(HomeLayout::Shelves);
    ui.set_has_installed_providers(true);
    ui.set_providers(ModelRc::new(VecModel::from(vec![SharedString::from(
        "SampleCine",
    )])));
    ui.set_selected_provider("SampleCine".into());
    ui.global::<HomeActions>().set_has_settings(true);

    let preview = ui.global::<HomePreview>();
    preview.set_has_item(true);
    preview.set_title("Example Starfarer".into());
    preview.set_rating_text("Rating: 6.3".into());
    preview.set_rating_score("6.3".into());
    preview.set_rating_tone("mid".into());
    preview.set_year_text("2024".into());
    preview.set_content_rating("TV-14".into());
    preview.set_duration_text("118m".into());
    preview.set_plot("A crisp featured description with cast and genre pills.".into());
    preview.set_cast_text("Cast: Sample Actor A, Sample Actor B".into());
    preview.set_genres_text("Reality • Drama".into());
    preview.set_tags(ModelRc::new(VecModel::from(vec![
        SharedString::from("Reality"),
        SharedString::from("Drama"),
    ])));
    preview.set_backdrop(gradient_image(1280, 720, (42, 68, 120)));
    preview.set_logo(gradient_image(360, 100, (220, 180, 60)));
    preview.set_slide_index(0);
    preview.set_slide_count(3);
    preview.set_can_next(true);
}

fn assert_static_home_skeleton(ui: &CloudStream, window: &MinimalSoftwareWindow) {
    ui.set_starting(false);
    ui.set_tab(0);
    ui.set_home_layout(HomeLayout::Shelves);
    ui.set_has_installed_providers(true);
    ui.set_providers(ModelRc::new(VecModel::from(vec![SharedString::from(
        "SampleCine",
    )])));
    ui.set_selected_provider("SampleCine".into());
    ui.set_home_loading(true);
    ui.set_home_shelves(ModelRc::default());
    ui.set_continue_items(ModelRc::default());
    let preview = ui.global::<HomePreview>();
    preview.set_has_item(false);
    preview.set_loading(false);

    // Settle initial transition from starting=true -> false, then verify zero animation churn.
    let _ = render(window, WIDTH, HEIGHT);
    std::thread::sleep(std::time::Duration::from_millis(220));
    let frame_a = render(window, WIDTH, HEIGHT);
    assert_non_blank(&frame_a, "home-static-skeleton");
    std::thread::sleep(std::time::Duration::from_millis(80));
    let frame_b = render(window, WIDTH, HEIGHT);
    // Ignore the 2 px TopBar busy hairline at y=0..=1; the entire Home skeleton body must be static.
    let body_start = (4 * WIDTH) as usize;
    let diff_pixels = frame_a
        .iter()
        .skip(body_start)
        .zip(frame_b.iter().skip(body_start))
        .filter(|(a, b)| a != b)
        .count();
    assert_eq!(
        diff_pixels, 0,
        "static Home loading skeleton body must not animate across ticks"
    );

    ui.set_continue_items(ModelRc::new(VecModel::from(vec![PosterItem {
        title: "Sample Resume".into(),
        provider: "SampleCine".into(),
        url: "https://samplecine.test/r1".into(),
        ..PosterItem::default()
    }])));
    let with_continue = render(window, WIDTH, HEIGHT);
    assert_ne!(
        frame_a, with_continue,
        "Continue watching row must render over the static Home skeleton when present"
    );
    ui.set_continue_items(ModelRc::default());
    ui.set_home_loading(false);
}

#[test]
fn home_featured_hero_and_top_right_actions_render_cleanly() {
    let window = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
    window.set_size(PhysicalSize::new(WIDTH, HEIGHT));
    slint::platform::set_platform(Box::new(HeadlessPlatform(window.clone()))).expect("platform");

    let ui = CloudStream::new().expect("window");
    assert_static_home_skeleton(&ui, &window);
    populate_featured_hero(&ui);

    let with_logo = render(&window, WIDTH, HEIGHT);
    assert_non_blank(&with_logo, "home-hero-with-logo");

    // Hovering the transparent left nav rail expands labels and renders the gradient shadow scrim.
    window.dispatch_event(WindowEvent::PointerMoved {
        position: LogicalPosition::new(24.0, 400.0),
    });
    std::thread::sleep(std::time::Duration::from_millis(220));
    let nav_expanded = render(&window, WIDTH, HEIGHT);
    assert_ne!(
        with_logo, nav_expanded,
        "hovering the left nav rail must visibly expand nav tabs with shadow"
    );
    window.dispatch_event(WindowEvent::PointerExited);
    std::thread::sleep(std::time::Duration::from_millis(220));

    ui.global::<HomePreview>().set_logo(Image::default());
    let without_logo = render(&window, WIDTH, HEIGHT);
    assert_non_blank(&without_logo, "home-hero-title-fallback");
    assert_ne!(
        with_logo, without_logo,
        "logo image vs title text fallback must render visibly different frames"
    );

    let narrow = render(&window, 900, 640);
    assert_non_blank(&narrow, "home-hero-narrow");

    ui.set_tab(2);
    ui.global::<SearchScope>().set_provider("SampleCine".into());
    let scoped_search = render(&window, WIDTH, HEIGHT);
    assert_non_blank(&scoped_search, "scoped-search");
}
