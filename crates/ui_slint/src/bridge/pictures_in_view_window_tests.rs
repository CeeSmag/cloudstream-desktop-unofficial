//! Every picture in view is loaded, whatever the window's size and however it came to that size:
//! the real pages, laid out and painted by the headless renderer, tell Rust how much of them is
//! seen. What is in view is asked of the page itself, by pressing on it.

use std::cell::RefCell;
use std::ops::Range;
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use app_services::{PlaybackItem, PlaybackKind};
use core_model::{EpisodeInfo, LoadDetails, SearchResult};
use poster_artwork::{ArtworkError, ArtworkFetcher, ArtworkLoader, ArtworkLoaderConfig};
use slint::platform::{PointerEventButton, WindowEvent};
use slint::{ComponentHandle, LogicalPosition, Model, ModelRc, VecModel};

use crate::bridge::catalog_events::show_details;
use crate::bridge::details_lifecycle::teardown_details;
use crate::bridge::details_loading::show_details_pending;
use crate::bridge::details_page::details_page;
use crate::bridge::layer_lifecycle::on_layer4_enter;
use crate::bridge::player_exit::exit_player;
use crate::bridge::poster_hydrate::hydrate_poster_images;
use crate::bridge::session::DetailsTarget;
use crate::bridge::surface_reconcile::drain_ready_pictures;
use crate::bridge::test_bridge::TestBridge;
use crate::bridge::viewport_hydration::wire_viewport_events;
use crate::ui_events::PosterKind;
use crate::{PosterItem, TitlePageExtras};

/// Tiles loaded beside the seen ones, and kept a little further out (`details_viewport.rs`).
const BESIDE_VIEW: usize = 6;
const RECOMMENDED: usize = 40;
/// Longer than the 180 ms a row takes to move.
const MOVED: Duration = Duration::from_millis(260);
/// Window sizes from small to large, the owner's maximised one (1700) among them.
const WINDOWS: [(u32, u32); 5] = [
    (900, 700),
    (1280, 800),
    (1700, 960),
    (1920, 1080),
    (2560, 1440),
];

/// Tiny valid 1x1 PNG.
const ONE_PIXEL_PNG: &[u8] = &[
    0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x02, 0x00, 0x00, 0x00, 0x90, 0x77, 0x53,
    0xDE, 0x00, 0x00, 0x00, 0x0C, 0x49, 0x44, 0x41, 0x54, 0x08, 0xD7, 0x63, 0xF8, 0xCF, 0xC0, 0x00,
    0x00, 0x03, 0x01, 0x01, 0x00, 0x18, 0xDD, 0x8D, 0xB0, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4E,
    0x44, 0xAE, 0x42, 0x60, 0x82,
];

/// Answers every address with a picture at once and notes the addresses.
#[derive(Default)]
struct Pictures(Mutex<Vec<String>>);

impl Pictures {
    fn forget(&self) {
        self.0.lock().expect("addresses").clear();
    }

    fn asked(&self) -> usize {
        self.0.lock().expect("addresses").len()
    }
}

impl ArtworkFetcher for Pictures {
    fn fetch(&self, url: &str, _headers: &[(String, String)]) -> Result<Vec<u8>, ArtworkError> {
        self.0.lock().expect("addresses").push(url.to_owned());
        Ok(ONE_PIXEL_PNG.to_vec())
    }
}

/// The app's window on a low-end PC: no picture is kept once it is out of view.
struct Rig {
    bridge: TestBridge,
    pictures: Arc<Pictures>,
    /// Recommended titles pressed on.
    pressed: Rc<RefCell<Vec<i32>>>,
}

impl Rig {
    fn new(label: &str, (width, height): (u32, u32)) -> Self {
        let pictures = Arc::new(Pictures::default());
        let loader = Arc::new(ArtworkLoader::new(
            Arc::clone(&pictures) as Arc<dyn ArtworkFetcher>,
            ArtworkLoaderConfig {
                workers: 2,
                memory_budget_bytes: 0,
                disk: None,
                ephemeral_disk: None,
            },
        ));
        let mut bridge = TestBridge::with_artwork(label, loader);
        bridge.ctx.picture_pool_bytes = 0;
        bridge.ctx.images.with(|store| store.set_pool_budget(0));
        wire_viewport_events(&bridge.ctx, &bridge.ui);
        let pressed = Rc::new(RefCell::new(Vec::new()));
        let record = Rc::clone(&pressed);
        bridge
            .ui
            .global::<TitlePageExtras>()
            .on_open_recommendation(move |index| record.borrow_mut().push(index));
        bridge.ui.set_starting(false);
        bridge.resize(width, height);
        bridge.ui.show().expect("shown");
        Self {
            bridge,
            pictures,
            pressed,
        }
    }

    /// Opens a title page the way the app does: empty with a spinner first, then filled.
    fn open(&self, details: LoadDetails) {
        let ctx = &self.bridge.ctx;
        let target = DetailsTarget {
            provider: "SampleCine".to_owned(),
            url: details.url.clone(),
            ..DetailsTarget::default()
        };
        let name = details.name.clone();
        show_details_pending(ctx, &name, "");
        self.bridge.draw();
        let page = details_page(&ctx.services, target, details, name);
        show_details(ctx, &self.bridge.ui, page);
        self.settle();
    }

    /// Plays something over the title page and comes back.
    fn play_and_leave(&self, kind: PlaybackKind) {
        let (ctx, ui) = (&self.bridge.ctx, &self.bridge.ui);
        ctx.session.borrow_mut().target = Some(PlaybackItem {
            provider: "SampleCine".to_owned(),
            media_key: "film".to_owned(),
            title: "Sample Film".to_owned(),
            detail_url: "https://p.test/film".to_owned(),
            poster_url: None,
            season: None,
            episode: None,
            next_episode: None,
            kind,
        });
        ui.set_player_open(true);
        on_layer4_enter(ctx, ui);
        self.settle();
        assert!(
            self.recommended().is_empty(),
            "nothing is kept beside a video"
        );
        exit_player(ctx, ui, None);
        self.settle();
    }

    /// Paints until no picture is on its way any more.
    fn settle(&self) {
        let deadline = Instant::now() + Duration::from_secs(5);
        let mut quiet = 0;
        let mut asked = self.pictures.asked();
        while quiet < 3 {
            assert!(Instant::now() < deadline, "pictures never stop coming");
            self.bridge.draw();
            std::thread::sleep(Duration::from_millis(15));
            let ctx = &self.bridge.ctx;
            drain_ready_pictures(&self.bridge.ui, &ctx.images, &ctx.picture_batch);
            let now = self.pictures.asked();
            quiet = if now == asked { quiet + 1 } else { 0 };
            asked = now;
        }
    }

    /// The recommended titles whose poster shows.
    fn recommended(&self) -> Vec<usize> {
        let extras = self.bridge.ui.global::<TitlePageExtras>();
        shown(extras.get_recommendations().iter().map(|row| row.image))
    }

    fn press(&self, x: f32, y: f32) {
        let position = LogicalPosition::new(x, y);
        let button = PointerEventButton::Left;
        let window = self.bridge.ui.window();
        window.dispatch_event(WindowEvent::PointerPressed { position, button });
        window.dispatch_event(WindowEvent::PointerReleased { position, button });
    }

    /// The recommended title at this place of the window.
    fn title_at(&self, x: f32, y: f32) -> Option<usize> {
        self.pressed.borrow_mut().clear();
        self.press(x, y);
        let index = self.pressed.borrow().first().copied();
        index.and_then(|index| usize::try_from(index).ok())
    }

    /// The recommended titles in view, from the row's left end to its right end.
    fn titles_in_view(&self) -> Range<usize> {
        let size = self.bridge.ui.window().size();
        let (width, height) = (size.width as f32, size.height as f32);
        let y = steps(height - 4.0, 0.0)
            .find(|y| self.title_at(width / 2.0, *y).is_some())
            .expect("the row is on screen");
        let first = steps(0.0, width).find_map(|x| self.title_at(x, y));
        let last = steps(width - 1.0, 0.0).find_map(|x| self.title_at(x, y));
        first.expect("a first title")..last.expect("a last title") + 1
    }

    /// Every poster in view is loaded, and few more than those.
    fn assert_loaded_in_view(&self, when: &str) {
        let (view, loaded) = (self.titles_in_view(), self.recommended());
        assert!(
            view.clone().all(|index| loaded.contains(&index)),
            "{when}: in view {view:?}, loaded {loaded:?}"
        );
        assert!(
            loaded.len() <= view.len() + 2 * BESIDE_VIEW,
            "{when}: in view {view:?}, loaded far more: {loaded:?}"
        );
    }

    /// Moves the recommended row with the remote's focus, as far as title `index`.
    fn focus_recommended(&self, index: i32) {
        self.bridge.ui.set_focus_visible(true);
        self.bridge.ui.set_focus_row(1); // the row below the buttons: the film has no episodes
        self.bridge.ui.set_focus_col(index);
        let started = Instant::now();
        while started.elapsed() < MOVED {
            self.bridge.draw();
        }
        self.settle();
    }
}

/// Places from `from` to `to`, closer together than the gap between two tiles.
fn steps(from: f32, to: f32) -> impl Iterator<Item = f32> {
    let step = if to > from { 8.0 } else { -8.0 };
    std::iter::successors(Some(from), move |at| Some(at + step))
        .take_while(move |at| (to - at) * step > 0.0)
}

fn shown(images: impl Iterator<Item = slint::Image>) -> Vec<usize> {
    images
        .enumerate()
        .filter(|(_, image)| image.size().width > 0)
        .map(|(index, _)| index)
        .collect()
}

fn film() -> LoadDetails {
    LoadDetails {
        name: "Sample Film".to_owned(),
        url: "https://p.test/film".to_owned(),
        api_name: "SampleCine".to_owned(),
        plot: Some("A plot.".to_owned()),
        recommendations: (0..RECOMMENDED)
            .map(|index| SearchResult {
                name: format!("Title {index}"),
                url: format!("https://p.test/{index}"),
                poster_url: Some(format!("https://img.test/rec-{index}.png")),
                api_name: "SampleCine".to_owned(),
                ..SearchResult::default()
            })
            .collect(),
        ..LoadDetails::default()
    }
}

fn series(episodes: i32) -> LoadDetails {
    LoadDetails {
        name: "Sample Show".to_owned(),
        url: "https://p.test/show".to_owned(),
        api_name: "SampleCine".to_owned(),
        episodes: (1..=episodes)
            .map(|number| EpisodeInfo {
                data: format!("ep-{number}"),
                season: Some(1),
                episode: Some(number),
                poster_url: Some(format!("https://img.test/ep-{number}.png")),
                ..EpisodeInfo::default()
            })
            .collect(),
        ..LoadDetails::default()
    }
}

#[test]
fn recommended_posters_in_view_are_loaded_on_opening_and_after_the_player() {
    let rig = Rig::new("recs_every_window", WINDOWS[0]);
    for (width, height) in WINDOWS {
        rig.bridge.resize(width, height);
        rig.open(film());
        rig.assert_loaded_in_view(&format!("opened at {width}x{height}"));
        rig.play_and_leave(PlaybackKind::Title);
        rig.assert_loaded_in_view(&format!("after the film at {width}x{height}"));
        rig.play_and_leave(PlaybackKind::Trailer);
        rig.assert_loaded_in_view(&format!("after the trailer at {width}x{height}"));
        teardown_details(&rig.bridge.ctx, &rig.bridge.ui);
        rig.bridge.draw();
    }
}

#[test]
fn recommended_posters_in_view_are_loaded_after_the_window_changes_size() {
    let rig = Rig::new("recs_resized", (1280, 800));
    rig.open(film());
    for (width, height) in [(1920, 1080), (900, 700), (1700, 700), (1700, 1400)] {
        rig.bridge.resize(width, height);
        rig.settle();
        rig.assert_loaded_in_view(&format!("resized to {width}x{height}"));
    }
}

#[test]
fn the_recommended_row_is_where_it_was_left_after_the_player() {
    let rig = Rig::new("recs_moved", (1700, 960));
    rig.open(film());
    rig.focus_recommended(15);
    let left_at = rig.titles_in_view();
    assert!(left_at.start > 8, "the row moved: {left_at:?}");
    rig.assert_loaded_in_view("moved sideways");

    rig.pictures.forget();
    rig.play_and_leave(PlaybackKind::Title);
    assert_eq!(rig.titles_in_view(), left_at);
    rig.assert_loaded_in_view("back from the player");
    assert!(
        rig.pictures.asked() <= left_at.len() + 2 * BESIDE_VIEW,
        "loaded once, for the place that is seen"
    );

    // Another title starts at its first recommendation.
    rig.open(film());
    assert_eq!(rig.titles_in_view().start, 0);
    rig.assert_loaded_in_view("the next title");
}

/// The page is on screen, empty, while the title loads, and tells its height only then. Filling it
/// used to forget that height, and a window higher than the assumed 800 stayed without the lower
/// episodes' stills until it was scrolled.
#[test]
fn episode_stills_in_view_are_loaded_in_a_high_window() {
    let rig = Rig::new("stills_high_window", (1280, 1440));
    rig.open(series(20));
    let columns = usize::try_from(rig.bridge.ui.get_episode_columns()).expect("columns");
    let loaded = shown(rig.bridge.ui.get_episodes().iter().map(|row| row.image));
    // From the first card (at about 530) to the window's edge fit seven rows of 118.
    assert!(
        loaded.len() >= (7 * columns).min(20),
        "{columns} columns, loaded {loaded:?}"
    );
}

/// Making the window only wider puts more titles into each row, and no scroll area tells of it.
#[test]
fn a_grid_loads_the_posters_a_wider_window_brings_into_view() {
    let rig = Rig::new("grid_wider_window", (900, 1000));
    let ui = &rig.bridge.ui;
    let posters: Vec<PosterItem> = (0..200)
        .map(|index| PosterItem {
            title: format!("Title {index}").into(),
            poster: format!("https://img.test/grid-{index}.png").into(),
            ..PosterItem::default()
        })
        .collect();
    ui.set_library_items(ModelRc::new(VecModel::from(posters)));
    ui.set_tab(3);
    rig.settle();
    hydrate_poster_images(&rig.bridge.ctx, PosterKind::Library);
    rig.settle();
    let loaded = || shown(ui.get_library_items().iter().map(|row| row.image)).len();
    let rows_in_view = 3; // 818 of 286 each
    let columns =
        |ui: &crate::CloudStream| usize::try_from(ui.get_grid_columns()).expect("columns");
    let narrow = columns(ui);
    assert!(loaded() >= rows_in_view * narrow);

    rig.bridge.resize(1900, 1000);
    rig.settle();
    let wide = columns(ui);
    assert!(wide > 2 * narrow, "{narrow} then {wide} columns");
    assert!(
        loaded() >= rows_in_view * wide,
        "{} loaded, {wide} columns",
        loaded()
    );
}

/// A recommended title may have the name of the page it is on; the page then keeps its title and
/// must still start at the top, where the app loads pictures for.
#[test]
fn a_title_of_the_same_name_opens_at_the_top() {
    let rig = Rig::new("same_name", (1280, 700));
    rig.open(series(40));
    rig.bridge.ui.set_focus_visible(true);
    rig.bridge.ui.set_focus_row(6);
    rig.settle();
    let down = rig.bridge.ui.get_details_scroll_y();
    assert!(down < -200.0, "scrolled to {down}");
    rig.open(series(40));
    let state_y = rig.bridge.ctx.session.borrow().viewports.details.scroll_y;
    assert_eq!((rig.bridge.ui.get_details_scroll_y(), state_y), (0.0, 0.0));
}
