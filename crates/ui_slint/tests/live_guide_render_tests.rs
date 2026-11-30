//! Home switches between the poster shelves and the live guide (docs/LIVE_TV.md): the guide draws
//! its groups, channels and panel, follows the chosen channel, and switching back shows the
//! shelves exactly as before. The player's live mode draws differently from a film's.
//!
//! Headless software renderer; one test per process because Slint's platform is set once.

use std::rc::Rc;
use std::time::{Duration, Instant};

use slint::platform::software_renderer::{MinimalSoftwareWindow, RepaintBufferType};
use slint::platform::{Platform, WindowAdapter};
use slint::{
    ComponentHandle, Image, Model, ModelRc, PhysicalSize, PlatformError, Rgb8Pixel,
    SharedPixelBuffer, SharedString, VecModel,
};
use ui_slint::{CloudStream, HomeLayout, LiveGuide, PosterItem, ShelfSection};

const WIDTH: u32 = 1280;
const HEIGHT: u32 = 800;
const CHANNELS: usize = 30;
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

fn distinct_colours(frame: &[Rgb8Pixel]) -> usize {
    let mut seen: Vec<(u8, u8, u8)> = frame.iter().map(|px| (px.r, px.g, px.b)).collect();
    seen.sort_unstable();
    seen.dedup();
    seen.len()
}

fn logo(seed: usize) -> Image {
    let mut buf = SharedPixelBuffer::<Rgb8Pixel>::new(48, 27);
    let shade = ((seed * 53) % 200) as u8;
    for px in buf.make_mut_slice() {
        *px = Rgb8Pixel::new(shade, 200 - shade, 120);
    }
    Image::from_rgb8(buf)
}

fn populate_shelves(ui: &CloudStream) {
    ui.set_starting(false);
    let items: Vec<PosterItem> = (0..8)
        .map(|i| PosterItem {
            title: format!("Film {i}").into(),
            image: logo(i),
            ..PosterItem::default()
        })
        .collect();
    let shelf = ShelfSection {
        title: "Popular".into(),
        items: ModelRc::new(VecModel::from(items)),
    };
    ui.set_home_shelves(ModelRc::new(VecModel::from(vec![shelf])));
    ui.set_selected_provider("SampleLive".into());
}

fn populate_guide(ui: &CloudStream) {
    let guide = ui.global::<LiveGuide>();
    let groups: Vec<SharedString> = ["★ Favourites", "Country A", "Country B"]
        .into_iter()
        .map(SharedString::from)
        .collect();
    guide.set_groups(ModelRc::new(VecModel::from(groups)));
    let channels: Vec<PosterItem> = (0..CHANNELS)
        .map(|i| PosterItem {
            title: format!("Channel {i}").into(),
            subtitle: format!("{:02}", i + 1).into(),
            url: format!("https://live.example/#{i}").into(),
            image: logo(i),
            ..PosterItem::default()
        })
        .collect();
    guide.set_channels(ModelRc::new(VecModel::from(channels)));
    guide.set_group_index(1);
    guide.set_channel_index(0);
    guide.set_panel_group("Country A".into());
    guide.set_panel_plot("Country A · News · 2 stream(s)".into());
    guide.set_playing_url("https://live.example/#2".into());
}

fn verify_guide_follows_the_channel(ui: &CloudStream, window: &MinimalSoftwareWindow) {
    let first = render_settled(window);
    ui.global::<LiveGuide>().set_channel_index(5);
    let fifth = render_settled(window);
    assert!(
        fifth != first,
        "choosing another channel redraws the list and the panel"
    );
    ui.global::<LiveGuide>()
        .set_channel_index(CHANNELS as i32 - 1);
    let last = render_settled(window);
    assert!(
        last != fifth,
        "the list scrolls to a channel below the fold"
    );
}

/// The search box shows what was typed and the list its matches; emptying it brings the group
/// back as it was.
fn verify_search_redraws_and_restores(ui: &CloudStream, window: &MinimalSoftwareWindow) {
    let guide = ui.global::<LiveGuide>();
    guide.set_channel_index(0);
    let group = render_settled(window);
    let channels = guide.get_channels();
    let found: Vec<PosterItem> = (0..2).filter_map(|i| channels.row_data(i)).collect();
    guide.set_search_text("Channel 1".into());
    guide.set_list_title("Search: “Channel 1”".into());
    guide.set_group_index(-1);
    guide.set_channels(ModelRc::new(VecModel::from(found)));
    let searching = render_settled(window);
    assert!(searching != group, "the search shows its text and matches");
    guide.set_search_text("".into());
    guide.set_list_title("".into());
    guide.set_group_index(1);
    guide.set_channels(channels);
    assert!(
        render_settled(window) == group,
        "an empty search shows the group again"
    );
}

fn verify_player_live_mode(ui: &CloudStream, window: &MinimalSoftwareWindow) {
    ui.set_player_open(true);
    ui.set_duration_ms(100_000.0);
    let film = render_settled(window);
    ui.set_player_live(true);
    let live = render_settled(window);
    assert!(
        live != film,
        "a live channel shows the LIVE pill instead of the seek bar"
    );
    ui.set_player_open(false);
    ui.set_player_live(false);
}

#[test]
fn live_guide_switches_with_the_layout_and_back() {
    let window = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
    window.set_size(PhysicalSize::new(WIDTH, HEIGHT));
    slint::platform::set_platform(Box::new(HeadlessPlatform(window.clone())))
        .expect("headless platform");
    let ui = CloudStream::new().expect("CloudStream window");
    populate_shelves(&ui);
    let shelves = render_settled(&window);

    populate_guide(&ui);
    ui.set_home_layout(HomeLayout::LiveGuide);
    let guide = render_settled(&window);
    assert!(guide != shelves, "the guide replaces the shelves");
    assert!(
        distinct_colours(&guide) > 20,
        "the guide is drawn, not blank"
    );
    verify_guide_follows_the_channel(&ui, &window);
    verify_search_redraws_and_restores(&ui, &window);
    verify_player_live_mode(&ui, &window);

    ui.set_home_layout(HomeLayout::Shelves);
    let back = render_settled(&window);
    assert!(
        back == shelves,
        "switching back shows the shelves exactly as before"
    );
}
