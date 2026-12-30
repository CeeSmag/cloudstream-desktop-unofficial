//! The player's "Find subtitles online" list at a small and a large window: every state looks its
//! own way and ends above the seek bar, and mouse and keyboard choose from it.
//!
//! Headless software renderer; one test per process because Slint's platform is set once. With
//! `CS_SCREENSHOT_DIR` set, every picture is written there.

use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;
use std::time::{Duration, Instant};

use slint::platform::software_renderer::{MinimalSoftwareWindow, RepaintBufferType};
use slint::platform::{Key, Platform, PointerEventButton, WindowAdapter, WindowEvent};
use slint::{
    ComponentHandle, LogicalPosition, ModelRc, PhysicalSize, PlatformError, Rgb8Pixel,
    SharedString, VecModel,
};
use ui_slint::{CloudStream, OnlineSubtitleItem, OnlineSubtitleList, SubtitleTiming, TrackChoice};

/// Longest wait for animations to settle.
const SETTLE_LIMIT: Duration = Duration::from_secs(2);
/// Rows at the window's bottom, from the seek bar down, that no panel may cover.
const BOTTOM_ROWS: usize = 91;
/// The most a panel's soft shadow changes a colour there; a panel over it changes more.
const SHADOW: u8 = 6;
const SUBTITLES: i32 = 2;
const LANGUAGES: i32 = 3;
const TIMING: i32 = 4;
const ONLINE: i32 = 5;

struct HeadlessPlatform(Rc<MinimalSoftwareWindow>);

impl Platform for HeadlessPlatform {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, PlatformError> {
        Ok(self.0.clone())
    }
}

type Picture = Vec<Rgb8Pixel>;

struct Screen {
    ui: CloudStream,
    window: Rc<MinimalSoftwareWindow>,
    picked: Rc<RefCell<Vec<String>>>,
}

impl Screen {
    fn render(&self) -> Picture {
        slint::platform::update_timers_and_animations();
        self.window.request_redraw();
        let PhysicalSize { width, height, .. } = self.window.size();
        let mut pixels = vec![Rgb8Pixel::new(0, 0, 0); (width * height) as usize];
        self.window.draw_if_needed(|renderer| {
            renderer.render(&mut pixels, width as usize);
        });
        pixels
    }

    /// The window once two pictures in a row are the same; a progress bar never stops, so then the
    /// last one of a moment.
    fn settled(&self, name: &str) -> Picture {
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
        self.save(&last, name);
        last
    }

    fn save(&self, picture: &Picture, name: &str) {
        let Ok(dir) = std::env::var("CS_SCREENSHOT_DIR") else {
            return;
        };
        let PhysicalSize { width, height, .. } = self.window.size();
        let mut bytes = format!("P6\n{width} {height}\n255\n").into_bytes();
        for pixel in picture {
            bytes.extend([pixel.r, pixel.g, pixel.b]);
        }
        let _ = std::fs::create_dir_all(&dir);
        let _ = std::fs::write(
            Path::new(&dir).join(format!("{name}_{width}x{height}.ppm")),
            bytes,
        );
    }

    fn with_panel(&self, panel: i32, name: &str) -> Picture {
        self.ui.set_player_open_panel(panel);
        self.settled(name)
    }

    fn list(&self) -> OnlineSubtitleList<'_> {
        self.ui.global::<OnlineSubtitleList>()
    }

    fn press(&self, key: impl Into<SharedString>) {
        let text: SharedString = key.into();
        let window = &self.window;
        window.dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
        window.dispatch_event(WindowEvent::KeyReleased { text });
        self.render();
    }

    fn click(&self, x: f32, y: f32) {
        let position = LogicalPosition::new(x, y);
        let button = PointerEventButton::Left;
        for event in [
            WindowEvent::PointerMoved { position },
            WindowEvent::PointerPressed { position, button },
            WindowEvent::PointerReleased { position, button },
        ] {
            self.window.dispatch_event(event);
        }
        self.render();
    }

    /// What was picked since the last look.
    fn picked(&self) -> Vec<String> {
        std::mem::take(&mut self.picked.borrow_mut())
    }

    fn panel(&self) -> i32 {
        self.ui.get_player_open_panel()
    }
}

/// Whether the player's seek bar and buttons look in `picture` as they do with no panel open.
fn is_bottom_free(picture: &Picture, closed: &Picture, width: u32) -> bool {
    let above = closed.len() - BOTTOM_ROWS * width as usize;
    let mut pairs = picture.iter().zip(closed).skip(above);
    pairs.all(|(now, before)| {
        let changes = [
            now.r.abs_diff(before.r),
            now.g.abs_diff(before.g),
            now.b.abs_diff(before.b),
        ];
        changes.iter().all(|change| *change <= SHADOW)
    })
}

fn language(name: &str, note: &str) -> OnlineSubtitleItem {
    OnlineSubtitleItem {
        is_language: true,
        text: name.into(),
        note: note.into(),
        ..OnlineSubtitleItem::default()
    }
}

fn file(address: &str, release: &str, note: &str, state: &str) -> OnlineSubtitleItem {
    OnlineSubtitleItem {
        text: release.into(),
        note: note.into(),
        is_doubtful: note.contains("another") || note.contains("Machine"),
        address: address.into(),
        state: state.into(),
        is_showing: state == "On",
        is_loading: state == "Adding…",
        ..OnlineSubtitleItem::default()
    }
}

/// Lines with their neighbours filled in, as the bridge does it.
fn rows(mut items: Vec<OnlineSubtitleItem>) -> ModelRc<OnlineSubtitleItem> {
    let files: Vec<i32> = (0..)
        .zip(&items)
        .filter(|(_, item)| !item.is_language)
        .map(|(at, _)| at)
        .collect();
    for (at, item) in (0..).zip(&mut items) {
        item.file_above = files
            .iter()
            .copied()
            .filter(|f| *f < at)
            .max()
            .unwrap_or(-1);
        item.file_below = files
            .iter()
            .copied()
            .filter(|f| *f > at)
            .min()
            .unwrap_or(-1);
    }
    ModelRc::new(VecModel::from(items))
}

fn found() -> ModelRc<OnlineSubtitleItem> {
    let fits = "Fits this video's length";
    let mut items = vec![
        language("Arabic", "9 found"),
        file("a1", "Sample.Film.2010.1080p.WEB-DL.DDP5.1.H.264-GROUP", fits, "On"),
        file(
            "a2",
            "Sample.Film.2010.1080p.AMZN.WEB-DL.DDP5.1.Atmos.H.264-ANOTHERLONGGROUP.translated.by.somebody",
            "Fits this video's length · Hearing impaired",
            "Added",
        ),
        file("a3", "Sample.Film.2010.720p.BluRay.x264-ELSE", fits, "Adding…"),
        file(
            "a4",
            "Sample.Film.2010.EXTENDED.BluRay.x264-LONG",
            "Made for another version",
            "Didn't load",
        ),
    ];
    for number in 5..10 {
        items.push(file(&format!("a{number}"), "Without a name", fits, ""));
    }
    items.push(language("English", "Nothing found"));
    items.push(language("Portuguese", "1 found"));
    items.push(file(
        "p1",
        "Sample.Film.2010.WEB-DL.AI.translated",
        "Fits this video's length · Machine-made · Brazil",
        "",
    ));
    rows(items)
}

fn names(names: &[&str]) -> ModelRc<SharedString> {
    let names = names.iter().map(|name| SharedString::from(*name));
    ModelRc::new(VecModel::from(names.collect::<Vec<_>>()))
}

fn clear(list: &OnlineSubtitleList<'_>) {
    list.set_rows(ModelRc::default());
    list.set_titles(ModelRc::default());
    list.set_message("".into());
    list.set_chosen_title("".into());
    list.set_can_retry(false);
    list.set_no_language(false);
    list.set_searching(false);
}

/// Every state looks its own way and leaves the seek bar free.
fn check_states(screen: &Screen, closed: &Picture) {
    let list = screen.list();
    let width = screen.window.size().width;
    let mut seen: Vec<Picture> = Vec::new();
    let mut check = |name: &str| {
        let picture = screen.with_panel(ONLINE, name);
        assert!(is_bottom_free(&picture, closed, width), "{name}");
        assert!(!seen.contains(&picture), "{name} looks its own way");
        seen.push(picture);
    };
    clear(&list);
    list.set_searching(true);
    list.set_rows(rows(vec![
        language("Arabic", "Searching…"),
        language("English", "Searching…"),
    ]));
    check("searching");
    list.set_searching(false);
    list.set_rows(rows(vec![
        language("Arabic", "Nothing found"),
        language("English", "Nothing found"),
    ]));
    check("nothing_found");
    list.set_rows(rows(vec![language("Arabic", "Not searched")]));
    list.set_message("Online subtitles are taking a break. Try again in 12 minutes.".into());
    check("limit");
    list.set_message("thesubtitledb.org can't be reached.".into());
    list.set_can_retry(true);
    check("failed");
    clear(&list);
    list.set_message("Choose a subtitle language first.".into());
    list.set_no_language(true);
    check("no_language");
    clear(&list);
    list.set_message("Which title is this?".into());
    list.set_titles(names(&[
        "Sample Kitchen (2023, film)",
        "Sample Kitchen (2024, film)",
        "The Sample Kitchen (2023, film)",
        "A Kitchen With a Name That Is Longer Than Any Panel Is Wide (2022, film)",
        "Kitchen (2023, film)",
    ]));
    check("which_title");
    clear(&list);
    list.set_rows(found());
    check("found");
    list.set_chosen_title("Sample Kitchen".into());
    check("found_for_title");
    list.set_chosen_title("".into());
}

/// Up and down pass over the languages, and Enter picks.
fn check_keys(screen: &Screen) {
    let list = screen.list();
    clear(&list);
    list.set_rows(found());
    screen.with_panel(ONLINE, "found");
    screen.press(Key::Escape);
    assert_eq!(screen.panel(), 0);
    screen.press("o");
    assert_eq!(screen.panel(), ONLINE, "O opens it");
    screen.press(Key::Return);
    assert_eq!(screen.picked(), ["a1"], "the first file is where it starts");
    screen.press(Key::DownArrow);
    screen.press(Key::DownArrow);
    screen.press(Key::UpArrow);
    screen.press(Key::Return);
    assert_eq!(screen.picked(), ["a2"]);
    for _ in 0..20 {
        screen.press(Key::DownArrow);
    }
    screen.settled("last_file");
    screen.press(" ");
    assert_eq!(
        screen.picked(),
        ["p1"],
        "past two languages, and it ends there"
    );
    let volume = screen.ui.get_volume();
    screen.press(Key::UpArrow);
    assert_eq!(
        screen.ui.get_volume(),
        volume,
        "the player does not hear it"
    );
}

/// Left goes back to the Subtitles panel; Escape and the key that opened the list close it.
fn check_ways_out(screen: &Screen) {
    screen.press(Key::LeftArrow);
    assert_eq!(screen.panel(), SUBTITLES);
    screen.press("o");
    screen.press(Key::Escape);
    assert_eq!(screen.panel(), 0);
    screen.press("o");
    screen.press("o");
    assert_eq!(screen.panel(), 0, "the same key closes it");
}

fn check_titles_and_buttons(screen: &Screen) {
    let list = screen.list();
    clear(&list);
    list.set_message("Which title is this?".into());
    list.set_titles(names(&["One (film)", "Two (film)"]));
    screen.with_panel(ONLINE, "which_title");
    screen.press(Key::DownArrow);
    screen.press(Key::DownArrow);
    screen.press(Key::Return);
    assert_eq!(screen.picked(), ["title 1"]);

    clear(&list);
    list.set_message("thesubtitledb.org can't be reached.".into());
    list.set_can_retry(true);
    screen.settled("failed");
    screen.press(Key::Return);
    assert_eq!(screen.picked(), ["retry"]);

    clear(&list);
    list.set_no_language(true);
    list.set_message("Choose a subtitle language first.".into());
    screen.settled("no_language");
    screen.press(Key::Return);
    assert_eq!(screen.panel(), LANGUAGES);
}

/// A click on a file picks that one, and the keys go on from there.
fn check_mouse(screen: &Screen) {
    let list = screen.list();
    clear(&list);
    list.set_rows(found());
    screen.with_panel(ONLINE, "found");
    let x = screen.window.size().width as f32 - 32.0 - 200.0;
    // The list begins below the panel's title; the third line is the second file.
    screen.click(x, 72.0 + 65.0 - 26.0 + 2.5 * 60.0);
    assert_eq!(screen.picked(), ["a2"]);
    screen.press(Key::DownArrow);
    screen.press(Key::Return);
    assert_eq!(screen.picked(), ["a3"]);
    screen.window.dispatch_event(WindowEvent::PointerExited);
}

/// The Subtitles panel leads there, and so does a sync that left the subtitle alone.
fn check_ways_in(screen: &Screen, closed: &Picture) {
    let width = screen.window.size().width;
    let with = screen.with_panel(SUBTITLES, "subtitles");
    assert!(is_bottom_free(&with, closed, width));
    screen.list().set_available(false);
    let without = screen.with_panel(SUBTITLES, "subtitles_channel");
    assert!(with != without, "a channel has no such row");
    screen.press("o");
    assert_eq!(screen.panel(), SUBTITLES, "and no such key");

    let timing = screen.ui.global::<SubtitleTiming>();
    timing.set_available(true);
    timing.set_can_sync(true);
    timing.set_can_match(true);
    timing.set_moved(true);
    timing.set_sentence("Subtitles 12.35 s earlier, at this film's speed".into());
    timing.set_sync_refused(true);
    timing.set_sync_text(
        "Nothing changed: this subtitle does not seem to belong to this video. Choose another one."
            .into(),
    );
    let alone = screen.with_panel(TIMING, "sync_refused_channel");
    screen.list().set_available(true);
    let led_on = screen.with_panel(TIMING, "sync_find_another");
    assert!(alone != led_on, "the refusal offers another file");
    assert!(is_bottom_free(&led_on, closed, width), "above the seek bar");
    timing.set_sync_text("".into());
    timing.set_sync_refused(false);
}

fn tracks() -> ModelRc<TrackChoice> {
    let labels = ["Off", "Arabic (online) 1", "Arabic (online) 2", "English"];
    let choices = (-1..).zip(labels).map(|(id, label)| TrackChoice {
        label: label.into(),
        id,
        flag: if id == -1 { "" } else { "AR" }.into(),
        selected: id == 0,
    });
    ModelRc::new(VecModel::from(choices.collect::<Vec<_>>()))
}

#[test]
fn the_online_list_fits_every_window_and_is_worked_by_mouse_and_keys() {
    let window = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
    window.set_size(PhysicalSize::new(1280, 800));
    slint::platform::set_platform(Box::new(HeadlessPlatform(window.clone()))).expect("headless");
    let ui = CloudStream::new().expect("app window");
    ui.set_starting(false);
    ui.set_player_title("Example Show · Episode 1".into());
    ui.set_subtitle_tracks(tracks());
    ui.set_paused(true);
    ui.set_player_open(true);
    window.dispatch_event(WindowEvent::WindowActiveChanged(true));
    let picked = Rc::new(RefCell::new(Vec::new()));
    let screen = Screen { ui, window, picked };
    let list = screen.list();
    list.set_available(true);
    let note = |picked: &Rc<RefCell<Vec<String>>>| {
        let picked = Rc::clone(picked);
        move |what: String| picked.borrow_mut().push(what)
    };
    let pick = note(&screen.picked);
    list.on_pick(move |address| pick(address.into()));
    let pick = note(&screen.picked);
    list.on_pick_title(move |at| pick(format!("title {at}")));
    let pick = note(&screen.picked);
    list.on_retry(move || pick("retry".to_owned()));
    for (width, height) in [(760, 560), (1280, 800), (1920, 1080)] {
        screen.window.set_size(PhysicalSize::new(width, height));
        let closed = screen.with_panel(0, "player");
        check_states(&screen, &closed);
        check_keys(&screen);
        check_ways_out(&screen);
        check_titles_and_buttons(&screen);
        check_mouse(&screen);
        check_ways_in(&screen, &closed);
    }
}
