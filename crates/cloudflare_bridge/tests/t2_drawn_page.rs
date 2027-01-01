//! T2: a page that the app draws itself: its pictures come between the statuses, and what the viewer
//! does in them goes to the helper.
#![allow(clippy::expect_used, clippy::panic)] // test code: failing fast is the point

use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use cloudflare_bridge::{
    spawn_watcher, AllowedHosts, CardHost, CardPlacement, CloudflareEvent, HelperLaunch,
    PageAction, PageInput, PagePoint, PictureNews, WatchConfig, WatchHandle, FULL_SCALE,
};

const LIMIT: Duration = Duration::from_secs(5);
const CARD: CardPlacement = CardPlacement {
    visible: true,
    host: CardHost::Picture { scale: FULL_SCALE },
    right: 24,
    bottom: 24,
    width: 2,
    height: 2,
};

struct Rig {
    dir: PathBuf,
    watch: WatchHandle,
}

impl Rig {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("cs_cf_drawn_{name}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("dir");
        let args = ["--mode", "watch", "--exchange", &dir.to_string_lossy()].map(str::to_owned);
        let watch = spawn_watcher(WatchConfig {
            exchange: dir.clone().into(),
            allowed: AllowedHosts::default(),
            helper: Some(HelperLaunch {
                program: PathBuf::from(env!("CARGO_BIN_EXE_fake_verify_helper")),
                args: args.to_vec(),
            }),
            passes: None,
        });
        watch.set_ask_first(false);
        watch.place_card(CARD);
        Self { dir, watch }
    }

    fn ask(&self, id: &str) {
        let text = format!("id={id}\nhost=site.test\nurl=https://site.test/{id}\nmethod=GET\n");
        let waiting = self.dir.join(format!("request-{id}.tmp"));
        std::fs::write(&waiting, text).expect("write");
        std::fs::rename(waiting, self.dir.join(format!("request-{id}.txt"))).expect("rename");
    }

    fn wait_for(&self, is_wanted: impl Fn(&CloudflareEvent) -> bool) {
        while !is_wanted(&self.watch.events.recv_timeout(LIMIT).expect("an event")) {}
    }

    /// The next change of the picture after `serial`.
    fn news(&self, serial: u64) -> PictureNews {
        let end = Instant::now() + LIMIT;
        loop {
            if let Some(news) = self.watch.picture().newer_than(serial) {
                return news;
            }
            assert!(Instant::now() < end, "no news after {serial}");
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    fn commands(&self) -> String {
        std::fs::read_to_string(self.dir.join("commands.log")).unwrap_or_default()
    }

    /// The commands as soon as they hold `text`.
    fn commands_with(&self, text: &str) -> String {
        let end = Instant::now() + LIMIT;
        while !self.commands().contains(text) {
            assert!(Instant::now() < end, "no {text:?}: {}", self.commands());
            std::thread::sleep(Duration::from_millis(2));
        }
        self.commands()
    }
}

impl Drop for Rig {
    fn drop(&mut self) {
        self.watch.stop();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn press(page: u64, x: u32) -> PageInput {
    PageInput {
        page,
        action: PageAction::Press(PagePoint { x, y: 0 }),
    }
}

#[test]
fn the_page_s_picture_reaches_the_app_between_the_statuses() {
    let rig = Rig::new("between");
    let wakes = Arc::new(AtomicUsize::new(0));
    let counted = Arc::clone(&wakes);
    rig.watch.wake_with(move || {
        counted.fetch_add(1, Ordering::SeqCst);
    });
    rig.ask("drawn-1");
    rig.wait_for(|event| matches!(event, CloudflareEvent::Shown { .. }));
    rig.wait_for(|event| matches!(event, CloudflareEvent::StandsStill { is_still: true, .. }));
    let picture = rig.news(0).picture.expect("a picture");
    assert_eq!((picture.page, picture.width, picture.height), (1, 2, 2));
    assert_eq!(picture.rgb.as_slice(), b"\nquit\npassed");
    // Verifying, shown and stands-still, and the picture. The app is woken after each of them is there to be
    // found, so the last call may come after this thread has seen them all.
    let end = Instant::now() + LIMIT;
    while wakes.load(Ordering::SeqCst) < 4 {
        assert!(Instant::now() < end, "woken {wakes:?} times");
        std::thread::sleep(Duration::from_millis(2));
    }
}

#[test]
fn a_helper_that_dies_in_the_middle_of_a_picture_leaves_none() {
    let rig = Rig::new("cut");
    rig.ask("cut-1");
    let end = Instant::now() + LIMIT;
    let mut serial = 0;
    loop {
        assert!(Instant::now() < end, "the picture stayed");
        let news = rig.news(serial);
        serial = news.serial;
        match news.picture {
            Some(picture) => assert_eq!(picture.page, 1, "the second one never came whole"),
            None => break,
        }
    }
    rig.ask("drawn-2");
    rig.wait_for(|event| matches!(event, CloudflareEvent::Shown { id, .. } if id == "drawn-2"));
    assert!(rig.news(serial).picture.is_some(), "the next helper's");
}

#[test]
fn what_the_viewer_does_goes_on_at_once_and_in_order() {
    let rig = Rig::new("input");
    rig.watch.page_input(press(1, 99));
    rig.ask("drawn-1");
    rig.wait_for(|event| matches!(event, CloudflareEvent::StandsStill { .. }));
    for x in 0..50 {
        rig.watch.page_input(press(1, x));
    }
    let commands = rig.commands_with("press\t49\t");
    let pressed: Vec<&str> = commands
        .lines()
        .filter(|line| line.starts_with("input"))
        .collect();
    let expected: Vec<String> = (0..50)
        .map(|x| format!("input\t1\tpress\t{x}\t0"))
        .collect();
    assert_eq!(
        pressed, expected,
        "without the one before there was a helper"
    );
}

/// The viewer clicks while the card moves and checks come and go: clicks keep their order, and so do the
/// card's places, the last of which the helper knows.
#[test]
fn race_clicks_against_a_moving_card_keep_both_in_order() {
    const STEPS: u32 = 400;
    let rig = Rig::new("race");
    rig.ask("drawn-1");
    rig.wait_for(|event| matches!(event, CloudflareEvent::StandsStill { .. }));
    // The pauses move the steps against the watcher's rounds, so that they meet at every point of one.
    for step in 1..=STEPS {
        rig.watch.page_input(press(1, step));
        rig.watch.place_card(CardPlacement {
            right: step,
            ..CARD
        });
        if step % 7 == 0 {
            std::thread::sleep(Duration::from_millis(u64::from(step % 5)));
        }
    }
    rig.commands_with(&format!("press\t{STEPS}\t"));
    let commands = rig.commands_with(&format!("picture:1000\t{STEPS}\t"));
    let numbers = |word: &str, at: usize| -> Vec<u32> {
        let lines = commands.lines().filter(|line| line.starts_with(word));
        lines
            .filter_map(|line| line.split('\t').nth(at)?.parse().ok())
            .collect()
    };
    let all: Vec<u32> = (1..=STEPS).collect();
    assert_eq!(numbers("input", 3), all);
    assert_eq!(numbers("card", 3).get(1..), Some(all.as_slice()));
}
