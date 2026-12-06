//! Plugin updates on screen (docs/PLUGIN_UPDATES.md): an outdated installed plugin draws
//! differently from an up-to-date one (highlight, badge, Update button), and the top bar shows the
//! notice only while some plugin can be updated.
//!
//! Headless software renderer; one test per process because Slint's platform is set once.

use std::rc::Rc;
use std::time::{Duration, Instant};

use slint::platform::software_renderer::{MinimalSoftwareWindow, RepaintBufferType};
use slint::platform::{Platform, WindowAdapter};
use slint::{ComponentHandle, ModelRc, PhysicalSize, PlatformError, Rgb8Pixel, VecModel};
use ui_slint::{CloudStream, PluginItem, PluginUpdateState, PluginUpdates};

const WIDTH: u32 = 1280;
const HEIGHT: u32 = 800;
/// Longest wait for animations to settle.
const SETTLE_LIMIT: Duration = Duration::from_secs(2);
/// The Settings tab, its Extensions page and the Plugins tab.
const SETTINGS_TAB: i32 = 4;
const EXTENSIONS_PAGE: i32 = 2;
const PLUGINS_TAB: i32 = 1;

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

fn row(update: PluginUpdateState) -> PluginItem {
    PluginItem {
        name: "SampleLive".into(),
        detail: "v3".into(),
        file_name: "SampleLive.cs3".into(),
        supported: true,
        update,
        latest: if update == PluginUpdateState::Outdated {
            "v4".into()
        } else {
            "".into()
        },
        ..PluginItem::default()
    }
}

fn show_rows(ui: &CloudStream, rows: Vec<PluginItem>) {
    ui.set_plugins(ModelRc::new(VecModel::from(rows)));
}

fn verify_rows(ui: &CloudStream, window: &MinimalSoftwareWindow) {
    show_rows(ui, vec![row(PluginUpdateState::Unknown)]);
    let unchecked = render_settled(window);
    show_rows(ui, vec![row(PluginUpdateState::UpToDate)]);
    let current = render_settled(window);
    assert!(current != unchecked, "an up-to-date plugin shows its badge");
    show_rows(ui, vec![row(PluginUpdateState::Outdated)]);
    let outdated = render_settled(window);
    assert!(
        outdated != current,
        "an outdated plugin is highlighted with its badge and Update button"
    );
    let mut with_fallback = row(PluginUpdateState::Outdated);
    with_fallback.rollback_version = "v2".into();
    with_fallback.update_note = "Update to v4 failed — kept v3".into();
    show_rows(ui, vec![with_fallback]);
    let fallback_frame = render_settled(window);
    assert!(
        fallback_frame != outdated,
        "rollback button and inline failure note render on the plugin row"
    );
}

fn verify_update_all(ui: &CloudStream, window: &MinimalSoftwareWindow) {
    let updates = ui.global::<PluginUpdates>();
    updates.set_count(1);
    let one = render_settled(window);
    updates.set_count(2);
    let two = render_settled(window);
    assert!(two != one, "two or more updates offer Update all");
    updates.set_count(0);
}

/// The notice appears with the first outdated plugin and goes away with the last.
fn verify_top_bar_notice(ui: &CloudStream, window: &MinimalSoftwareWindow) {
    let updates = ui.global::<PluginUpdates>();
    updates.set_count(0);
    let none = render_settled(window);
    updates.set_count(1);
    let one = render_settled(window);
    assert!(one != none, "the top bar shows the notice");
    updates.set_count(0);
    assert!(render_settled(window) == none, "the notice goes away again");
}

#[test]
fn plugin_updates_mark_the_rows_and_the_top_bar() {
    let window = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
    window.set_size(PhysicalSize::new(WIDTH, HEIGHT));
    slint::platform::set_platform(Box::new(HeadlessPlatform(window.clone())))
        .expect("headless platform");
    let ui = CloudStream::new().expect("CloudStream window");
    ui.set_starting(false);
    ui.set_tab(SETTINGS_TAB);
    ui.set_settings_page_index(EXTENSIONS_PAGE);
    ui.set_extensions_tab(PLUGINS_TAB);
    verify_rows(&ui, &window);
    verify_update_all(&ui, &window);
    verify_top_bar_notice(&ui, &window);
}
