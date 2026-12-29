//! The player's Subtitles panel and its Timing panel at a small and a large window: both end
//! above the seek bar, and the Timing row shows only while subtitles are on.
//!
//! Headless software renderer; one test per process because Slint's platform is set once. With
//! `CS_SCREENSHOT_DIR` set, every picture is written there.

use std::cell::Cell;
use std::path::Path;
use std::rc::Rc;
use std::time::{Duration, Instant};

use slint::platform::software_renderer::{MinimalSoftwareWindow, RepaintBufferType};
use slint::platform::{Platform, WindowAdapter};
use slint::{ComponentHandle, ModelRc, PhysicalSize, PlatformError, Rgb8Pixel, VecModel};
use ui_slint::{CloudStream, SubtitleLineItem, SubtitleTiming, TrackChoice};

/// Longest wait for animations to settle.
const SETTLE_LIMIT: Duration = Duration::from_secs(2);
/// Rows at the window's bottom, from the seek bar down, that no panel may cover.
const BOTTOM_ROWS: usize = 91;
/// The most a panel's soft shadow changes a colour there; a panel over it changes more.
const SHADOW: u8 = 6;
const SUBTITLES: i32 = 2;
const TIMING: i32 = 4;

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

    /// The player with `panel` open, once two pictures in a row are the same.
    fn with_panel(&self, panel: i32, name: &str) -> Picture {
        self.ui.set_player_open_panel(panel);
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
}

fn tracks(selected: i32) -> ModelRc<TrackChoice> {
    let labels = ["Off", "English 1", "English 2", "Arabic", "French"];
    let choices = (-1..).zip(labels).map(|(id, label)| TrackChoice {
        label: label.into(),
        id,
        flag: if id == -1 { "" } else { "EN" }.into(),
        selected: id == selected,
    });
    ModelRc::new(VecModel::from(choices.collect::<Vec<_>>()))
}

fn move_to(ui: &CloudStream, value: &str, ms: &str) {
    let timing = ui.global::<SubtitleTiming>();
    timing.set_available(true);
    timing.set_moved(ms != "0");
    timing.set_value(value.into());
    timing.set_sentence(format!("Subtitles {value}").into());
    timing.set_ms_text(ms.into());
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

/// A film's worth of lines, one every four seconds.
fn lines() -> ModelRc<SubtitleLineItem> {
    let said = [
        "Where were you?",
        "I waited at the station until the last train had left, and nobody came",
        "No.",
    ];
    let rows = (0..1_500).zip(said.iter().cycle()).map(|(index, text)| {
        let seconds = index * 4;
        SubtitleLineItem {
            time: format!("{}:{:02}", seconds / 60, seconds % 60).into(),
            text: format!("{text} ({index})").into(),
        }
    });
    ModelRc::new(VecModel::from(rows.collect::<Vec<_>>()))
}

/// The list opens at the line the video is at, first, in the middle and at the end.
fn check_lines(screen: &Screen, closed: &Picture) {
    let timing = screen.ui.global::<SubtitleTiming>();
    let width = screen.window.size().width;
    let mut seen: Vec<Picture> = Vec::new();
    for (now, name) in [(0, "lines_first"), (700, "lines"), (1_499, "lines_last")] {
        screen.with_panel(TIMING, "timing_match");
        timing.set_line_now(now);
        timing.set_lines(lines());
        let picture = screen.with_panel(TIMING, name);
        assert!(
            is_bottom_free(&picture, closed, width),
            "{name} ends above the seek bar"
        );
        assert!(!seen.contains(&picture), "{name} shows its own lines");
        seen.push(picture);
        timing.set_lines(ModelRc::default());
    }
}

/// The panel while the film is listened to, and with the longest thing it says afterwards.
fn check_sync(screen: &Screen, closed: &Picture) {
    let timing = screen.ui.global::<SubtitleTiming>();
    let width = screen.window.size().width;
    let refused =
        "Nothing changed: this subtitle does not seem to belong to this video. Choose another one.";
    let inside =
        "This subtitle is part of the video, so it cannot be synced by itself. Use the steps below.";
    let mut seen: Vec<Picture> = Vec::new();
    for (name, text, syncing, is_refusal) in [
        ("sync_ready", "", false, false),
        (
            "sync_listening",
            "Listening to more of the film…",
            true,
            false,
        ),
        (
            "sync_goes_on",
            "No sure match yet. It goes on listening while you watch.",
            false,
            false,
        ),
        ("sync_moved", "Moved to where people speak.", false, false),
        ("sync_refused", refused, false, true),
        ("sync_inside", inside, false, false),
    ] {
        timing.set_can_sync(name != "sync_inside");
        timing.set_can_match(name != "sync_inside");
        timing.set_syncing(syncing);
        timing.set_sync_text(text.into());
        timing.set_sync_refused(is_refusal);
        timing.set_sync_goes_on(name == "sync_goes_on");
        let picture = screen.with_panel(TIMING, name);
        assert!(is_bottom_free(&picture, closed, width), "{name}");
        assert!(!seen.contains(&picture), "{name} looks its own way");
        seen.push(picture);
    }
    timing.set_sync_text("".into());
}

/// Leaving the panel ends a sync that holds the video, and leaves alone one that goes on; that
/// one shows at the top of the player.
fn check_leaving_the_panel(screen: &Screen, closed: &Picture) {
    let timing = screen.ui.global::<SubtitleTiming>();
    let cancelled = Rc::new(Cell::new(0));
    let count = Rc::clone(&cancelled);
    timing.on_cancel_sync(move || count.set(count.get() + 1));
    timing.set_syncing(true);
    screen.with_panel(TIMING, "sync_listening");
    screen.with_panel(0, "player");
    assert_eq!(cancelled.get(), 1);
    timing.set_syncing(false);
    timing.set_sync_goes_on(true);
    screen.with_panel(TIMING, "sync_goes_on");
    let playing = screen.with_panel(0, "player_syncing");
    assert_eq!(cancelled.get(), 1, "it goes on");
    assert!(playing != *closed, "and can be seen");
    timing.set_sync_goes_on(false);
}

fn check_at(screen: &Screen, width: u32, height: u32) {
    screen.window.set_size(PhysicalSize::new(width, height));
    let ui = &screen.ui;
    move_to(ui, "58 min 59.999 s earlier", "-3539999");
    let closed = screen.with_panel(0, "player");
    let subtitles = screen.with_panel(SUBTITLES, "subtitles");
    let longest = screen.with_panel(TIMING, "timing_longest");
    for (name, picture) in [("Subtitles", &subtitles), ("Timing", &longest)] {
        assert!(*picture != closed, "{name} opened");
        assert!(
            is_bottom_free(picture, &closed, width),
            "{name} ends above the seek bar in a {width}x{height} window"
        );
    }
    move_to(ui, "300 ms later", "300");
    let later = screen.with_panel(TIMING, "timing");
    assert!(later != longest, "the panel follows the delay");
    ui.global::<SubtitleTiming>().set_can_match(true);
    move_to(ui, "12.35 s earlier, at this film's speed", "-12350");
    check_sync(screen, &closed);
    check_leaving_the_panel(screen, &closed);
    move_to(ui, "300 ms later", "300");
    check_lines(screen, &closed);
    ui.global::<SubtitleTiming>().set_can_match(false);
    ui.global::<SubtitleTiming>().set_available(false);
    let without = screen.with_panel(SUBTITLES, "subtitles_off");
    assert!(without != subtitles, "no Timing row without subtitles");
}

#[test]
fn the_subtitle_panels_fit_small_and_large_windows() {
    let window = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
    window.set_size(PhysicalSize::new(1280, 800));
    slint::platform::set_platform(Box::new(HeadlessPlatform(window.clone()))).expect("headless");
    let ui = CloudStream::new().expect("app window");
    ui.set_starting(false);
    ui.set_player_title("Example Show · Episode 1".into());
    ui.set_subtitle_tracks(tracks(0));
    ui.set_paused(true);
    ui.set_player_open(true);
    let screen = Screen { ui, window };
    for (width, height) in [(760, 560), (1920, 1080)] {
        check_at(&screen, width, height);
    }
}
