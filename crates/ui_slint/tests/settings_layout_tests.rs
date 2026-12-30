//! Settings at every window size: nothing is drawn past the page's right edge (a plugin's buttons
//! once stuck out of their row), "Find a setting" shows only what fits, and a setting the app
//! points out is scrolled into view.
//!
//! Headless software renderer; one test per process because Slint's platform is set once. With
//! `CS_SCREENSHOT_DIR` set, every picture is written there.

use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;
use std::time::{Duration, Instant};

use slint::platform::software_renderer::{MinimalSoftwareWindow, RepaintBufferType};
use slint::platform::{Key, Platform, PointerEventButton, WindowAdapter, WindowEvent};
use slint::{ComponentHandle, ModelRc, PhysicalSize, PlatformError, Rgb8Pixel, VecModel};
use slint::{LogicalPosition, Model, SharedString};
use ui_slint::{
    AvailablePlugin, CloudStream, PluginItem, PluginList, PluginUpdateState, PluginUpdates,
    RepoDetail, RepoList, RepositoryItem, SettingsSection, SettingsView, WebViewDialog,
};

const SETTINGS_TAB: i32 = 4;
/// Longest wait for animations and the pointed-out row's timer.
const SETTLE_LIMIT: Duration = Duration::from_secs(2);
/// The page's right margin (`Theme.page-pad`), the scroll bar's place in it, and the height the
/// top bar's buttons take.
const PAGE_PAD: u32 = 36;
const SCROLL_BAR: u32 = 16;
const TOP_BAR: u32 = 72;

const SECTIONS: [(SettingsSection, &str); 9] = [
    (SettingsSection::Playback, "playback"),
    (SettingsSection::Languages, "languages"),
    (SettingsSection::Home, "home"),
    (SettingsSection::Plugins, "plugins"),
    (SettingsSection::Repositories, "repositories"),
    (SettingsSection::Performance, "performance"),
    (SettingsSection::Storage, "storage"),
    (SettingsSection::SiteChecks, "site_checks"),
    (SettingsSection::About, "about"),
];

struct HeadlessPlatform(Rc<MinimalSoftwareWindow>);

impl Platform for HeadlessPlatform {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, PlatformError> {
        Ok(self.0.clone())
    }
}

/// One rendered window.
#[derive(PartialEq)]
struct Frame {
    width: u32,
    height: u32,
    pixels: Vec<Rgb8Pixel>,
}

impl Frame {
    fn save(&self, name: &str) {
        let Ok(dir) = std::env::var("CS_SCREENSHOT_DIR") else {
            return;
        };
        let mut bytes = format!("P6\n{} {}\n255\n", self.width, self.height).into_bytes();
        for pixel in &self.pixels {
            bytes.extend([pixel.r, pixel.g, pixel.b]);
        }
        let path = Path::new(&dir).join(format!("{name}_{}x{}.ppm", self.width, self.height));
        let _ = std::fs::create_dir_all(&dir);
        let _ = std::fs::write(path, bytes);
    }

    /// The first row where something other than the background is right of the page.
    fn drawn_past_the_page(&self) -> Option<u32> {
        let from = (self.width - PAGE_PAD + 4) as usize;
        let to = (self.width - SCROLL_BAR) as usize;
        (TOP_BAR..self.height).find(|y| {
            let start = (*y * self.width) as usize;
            let strip = self
                .pixels
                .get(start + from..start + to)
                .unwrap_or_default();
            strip.iter().any(|pixel| Some(pixel) != strip.first())
        })
    }
}

struct Screen {
    ui: CloudStream,
    window: Rc<MinimalSoftwareWindow>,
}

impl Screen {
    fn render(&self) -> Frame {
        slint::platform::update_timers_and_animations();
        self.window.request_redraw();
        let PhysicalSize { width, height, .. } = self.window.size();
        let mut pixels = vec![Rgb8Pixel::new(0, 0, 0); (width * height) as usize];
        self.window.draw_if_needed(|renderer| {
            renderer.render(&mut pixels, width as usize);
        });
        Frame {
            width,
            height,
            pixels,
        }
    }

    /// Renders until two frames in a row are the same.
    fn settled(&self) -> Frame {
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
        last
    }

    fn view(&self) -> SettingsView<'_> {
        self.ui.global::<SettingsView>()
    }

    fn show(&self, section: SettingsSection) -> Frame {
        self.view().invoke_show(section, "".into());
        self.settled()
    }
}

fn strings(items: &[&str]) -> ModelRc<SharedString> {
    ModelRc::new(VecModel::from(
        items
            .iter()
            .map(|item| (*item).into())
            .collect::<Vec<SharedString>>(),
    ))
}

fn installed(name: &str, detail: &str, update: PluginUpdateState) -> PluginItem {
    PluginItem {
        name: name.into(),
        detail: detail.into(),
        file_name: format!("{name}.cs3").into(),
        supported: true,
        update,
        latest: "v772".into(),
        has_settings: true,
        ..PluginItem::default()
    }
}

/// Every kind of installed plugin, with the longest texts and the most buttons a tile can have.
fn installed_plugins() -> Vec<PluginItem> {
    let mut outdated = installed(
        "An Example Plugin With A Very Long Name Indeed",
        "v771 · 🇬🇧\u{a0}English",
        PluginUpdateState::Outdated,
    );
    outdated.rollback_version = "v770".into();
    outdated.trusted = true;
    outdated.update_note =
        "Update to v772 failed and the version before it was put back in its place".into();
    let mut refused = installed("ExampleGame", "v2", PluginUpdateState::Unknown);
    refused.supported = false;
    refused.note = "Not loaded: not a video plugin (it declares Others). You can remove it.".into();
    vec![
        outdated,
        installed(
            "ExampleTube",
            "v14 · 🇬🇧\u{a0}English",
            PluginUpdateState::UpToDate,
        ),
        installed(
            "SampleCine",
            "v9 · 🇮🇳\u{a0}Hindi",
            PluginUpdateState::UpToDate,
        ),
        refused,
    ]
}

fn offers(count: usize) -> Vec<AvailablePlugin> {
    (0..count)
        .map(|index| AvailablePlugin {
            key: format!("k{index}").into(),
            name: format!("Sample Provider {}", index + 1).into(),
            detail: "v3 · Example Community Repository · 🇯🇵\u{a0}Japanese · 148.2 KB".into(),
            description: "Films and series with subtitles in many languages, updated daily.".into(),
            installed: index % 7 == 3,
            ..AvailablePlugin::default()
        })
        .collect()
}

fn repositories() -> Vec<RepositoryItem> {
    [
        ("Example Community Repository", "42 plugins"),
        (
            "Sample Anime Sources With A Rather Long Name",
            "118 plugins",
        ),
        ("Archive of Films", "9 plugins"),
        ("Regional Channels", "1 plugin"),
        ("Someone's Own List", "0 plugins"),
    ]
    .iter()
    .map(|(name, plugins)| RepositoryItem {
        name: (*name).into(),
        url: "https://plugins.example.test/repo.json".into(),
        detail: "plugins.example.test · Added 2026-11-19".into(),
        plugin_count: (*plugins).into(),
        ..RepositoryItem::default()
    })
    .collect()
}

fn fill_settings(ui: &CloudStream) {
    ui.set_providers(strings(&["ExampleTube", "SampleCine"]));
    ui.set_has_installed_providers(true);
    ui.set_selected_provider("ExampleTube".into());
    ui.set_cache_size_labels(strings(&["128 MB", "256 MB", "512 MB"]));
    ui.set_cache_size_value("256 MB".into());
    ui.set_ahead_labels(strings(&["50%", "75%", "90%"]));
    ui.set_ahead_value("75%".into());
    ui.set_storage_labels(strings(&["1 GB", "2 GB", "5 GB"]));
    ui.set_storage_value("2 GB".into());
    ui.set_storage_fraction(0.64);
    ui.set_storage_label("1.28 GB of 2 GB used".into());
    ui.set_storage_rows(strings(&[
        "Posters · 740 MB",
        "Saved sources · 412 MB",
        "Subtitles · 128 MB",
        "Logs · 12 MB",
    ]));
    ui.set_perf_profile_labels(strings(&["Auto (recommended)", "Low-end", "High-end"]));
    ui.set_perf_profile_value("Auto (recommended)".into());
    ui.set_perf_pc_text("This PC: 16 GB RAM, 12 cores".into());
    ui.set_perf_state_text("Following the High-end preset for this PC".into());
    ui.set_worker_labels(strings(&["1", "2", "4", "Unlimited"]));
    ui.set_worker_value("4".into());
    ui.set_helper_idle_labels(strings(&["1 min", "5 min", "Never"]));
    ui.set_helper_idle_value("5 min".into());
    ui.set_helper_windows_labels(strings(&["1 window", "2 windows"]));
    ui.set_helper_windows_value("2 windows".into());
    ui.set_update_label("Version 0.6.9 is the newest".into());
    ui.set_update_version("0.6.9".into());
    ui.set_preferred_resolution_labels(strings(&["1080p", "2160p"]));
    ui.set_preferred_resolution_value("1080p".into());
    ui.set_audio_labels(strings(&["Stream default", "English"]));
    ui.set_audio_value("English".into());
    ui.set_subtitle_labels(strings(&["Spanish", "French", "German"]));
    ui.set_subtitle_chosen(strings(&["EN  English", "AR  Arabic", "FR  French"]));
    ui.set_subtitle_language_note("Downloads up to 40 subtitles: 13–14 per language".into());
    let webview = ui.global::<WebViewDialog>();
    webview.set_row_visible(true);
    webview.set_row_can_install(true);
    webview.set_row_text("Not installed. Sites that check visitors can't be verified".into());
}

fn fill_extensions(ui: &CloudStream) {
    ui.set_plugins(ModelRc::new(VecModel::from(installed_plugins())));
    ui.set_available_plugins(ModelRc::new(VecModel::from(offers(17))));
    ui.set_repositories(ModelRc::new(VecModel::from(repositories())));
    let list = ui.global::<PluginList>();
    list.set_languages(strings(&["All languages", "🇬🇧\u{a0}English"]));
    list.set_installed_total(4);
    list.set_installed_text("4".into());
    list.set_available_text("166".into());
    list.set_hidden_text("37 plugins that are not for video are hidden".into());
    list.set_has_more(true);
    let repos = ui.global::<RepoList>();
    repos.set_total_count(5);
    ui.global::<PluginUpdates>().set_count(2);
    let detail = ui.global::<RepoDetail>();
    detail.set_name("Example Community Repository".into());
    detail.set_summary("42 plugins · 5 installed".into());
    detail.set_languages(strings(&["All languages", "🇬🇧\u{a0}English"]));
    detail.set_plugins(ModelRc::new(VecModel::from(offers(12))));
}

/// Settings on `window`, filled with made-up plugins and values.
fn settings_on(window: Rc<MinimalSoftwareWindow>, ui: CloudStream) -> Screen {
    ui.set_starting(false);
    fill_settings(&ui);
    fill_extensions(&ui);
    ui.global::<SettingsView>().on_matches(|query, text| {
        let text = text.to_lowercase();
        query
            .to_lowercase()
            .split_whitespace()
            .all(|word| text.contains(word))
    });
    ui.set_tab(SETTINGS_TAB);
    Screen { ui, window }
}

fn nothing_leaves_the_page(screen: &Screen, width: u32, height: u32) {
    screen.window.set_size(PhysicalSize::new(width, height));
    let mut frames = Vec::new();
    for (section, name) in SECTIONS {
        frames.push((name, screen.show(section)));
    }
    screen.ui.global::<RepoList>().set_adding(true);
    frames.push(("add_repository", screen.show(SettingsSection::Repositories)));
    screen.ui.global::<RepoList>().set_adding(false);
    screen
        .ui
        .global::<RepoDetail>()
        .set_open_url("https://plugins.example.test/repo.json".into());
    frames.push(("repository", screen.show(SettingsSection::Repositories)));
    screen.ui.global::<RepoDetail>().set_open_url("".into());
    screen.view().set_query("video".into());
    frames.push(("search", screen.settled()));
    screen.view().set_query("".into());
    let repos = screen.ui.global::<RepoList>();
    repos.set_total_count(0);
    screen.ui.set_repositories(ModelRc::default());
    frames.push(("first_repository", screen.settled()));
    repos.set_total_count(5);
    screen
        .ui
        .set_repositories(ModelRc::new(VecModel::from(repositories())));
    for (name, frame) in &frames {
        frame.save(name);
    }
    for (name, frame) in &frames {
        assert_eq!(
            frame.drawn_past_the_page(),
            None,
            "{name} at {width}x{height} draws past its right edge (at this row)"
        );
    }
}

/// A search for something no setting has leaves only the hint, whatever category was open.
fn search_hides_what_does_not_fit(screen: &Screen) {
    screen.window.set_size(PhysicalSize::new(1280, 800));
    screen.show(SettingsSection::Storage);
    screen.view().set_query("zzzz".into());
    let nothing = screen.settled();
    nothing.save("search_nothing");
    screen.view().set_query("trailer".into());
    let one = screen.settled();
    one.save("search_trailer");
    assert!(nothing != one, "a setting that fits is shown");
    for query in ["missing subtitles online", "thesubtitledb"] {
        screen.view().set_query(query.into());
        let online = screen.settled();
        online.save("search_subtitles_online");
        assert!(online != nothing && online != one, "{query} is found");
    }
    screen.show(SettingsSection::Playback);
    screen.view().set_query("zzzz".into());
    assert!(
        screen.settled() == nothing,
        "the results do not depend on the category that was open"
    );
    screen.view().set_query("".into());
}

/// In a low window the last setting of a category is brought into view when it is pointed out.
fn a_pointed_out_row_is_scrolled_to(screen: &Screen) {
    screen.window.set_size(PhysicalSize::new(760, 560));
    let top = screen.show(SettingsSection::About);
    let view = screen.view();
    view.invoke_show(SettingsSection::About, "debug-logs".into());
    let before = view.get_row_request();
    let started = Instant::now();
    while view.get_row_request() == before && started.elapsed() < SETTLE_LIMIT {
        std::thread::sleep(Duration::from_millis(20));
        screen.render();
    }
    assert_ne!(view.get_row_request(), before, "the row told its place");
    let pointed = screen.render();
    pointed.save("pointed_out");
    assert!(top != pointed);
    assert!(
        view.get_row_y() > 0.0,
        "the row is below the window's top edge"
    );
}

/// The "more" menu of a tile opens with its button and does what its entry says.
fn a_tiles_menu_removes_the_plugin(screen: &Screen) {
    screen.window.set_size(PhysicalSize::new(1280, 800));
    let removed = Rc::new(RefCell::new(String::new()));
    let seen = Rc::clone(&removed);
    screen
        .ui
        .on_uninstall_plugin(move |file| *seen.borrow_mut() = file.to_string());
    let closed = screen.show(SettingsSection::Plugins);
    // The last button of the second tile in the first row.
    let position = LogicalPosition::new(1215.0, 285.0);
    let button = PointerEventButton::Left;
    for event in [
        WindowEvent::PointerMoved { position },
        WindowEvent::PointerPressed { position, button },
        WindowEvent::PointerReleased { position, button },
    ] {
        screen.window.dispatch_event(event);
    }
    let open = screen.settled();
    open.save("more_menu");
    assert!(open != closed, "the menu opened");
    // Past "Trust this plugin" and "Edit stored values" to "Remove".
    for key in [Key::DownArrow, Key::DownArrow, Key::DownArrow, Key::Return] {
        let text = SharedString::from(key);
        screen
            .window
            .dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
        screen
            .window
            .dispatch_event(WindowEvent::KeyReleased { text });
    }
    assert_eq!(removed.borrow().as_str(), "ExampleTube.cs3");
    screen.window.dispatch_event(WindowEvent::PointerExited);
}

/// The app's own menu opens over the Settings menu as it does over Home.
fn the_rail_opens_over_the_menu(screen: &Screen) {
    screen.window.set_size(PhysicalSize::new(1280, 800));
    screen.show(SettingsSection::Playback);
    let resting = screen.settled();
    screen.window.dispatch_event(WindowEvent::PointerMoved {
        position: LogicalPosition::new(24.0, 400.0),
    });
    std::thread::sleep(Duration::from_millis(220));
    let open = screen.settled();
    open.save("rail_open");
    assert!(open != resting);
    screen.window.dispatch_event(WindowEvent::PointerExited);
}

#[test]
fn settings_fit_every_window_and_can_be_searched() {
    let window = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
    window.set_size(PhysicalSize::new(1280, 800));
    slint::platform::set_platform(Box::new(HeadlessPlatform(window.clone()))).expect("headless");
    let screen = settings_on(window, CloudStream::new().expect("app window"));
    assert_eq!(screen.ui.get_plugins().row_count(), 4);
    for (width, height) in [
        (760, 560),
        (900, 640),
        (1180, 780),
        (1920, 1080),
        (2560, 1440),
    ] {
        nothing_leaves_the_page(&screen, width, height);
    }
    search_hides_what_does_not_fit(&screen);
    a_pointed_out_row_is_scrolled_to(&screen);
    the_rail_opens_over_the_menu(&screen);
    a_tiles_menu_removes_the_plugin(&screen);
}
