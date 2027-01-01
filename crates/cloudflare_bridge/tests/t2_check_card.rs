//! T2: checks that start by themselves, outlive the search that asked, and are skipped for a while.
#![allow(clippy::expect_used, clippy::panic)] // test code: failing fast is the point

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use cloudflare_bridge::{
    spawn_watcher, AllowedHosts, CardHost, CardPlacement, CloudflareEvent, HelperLaunch,
    WatchConfig, WatchHandle, CHECK_REFUSED,
};

const LIMIT: Duration = Duration::from_secs(5);
const CARD: CardPlacement = CardPlacement {
    visible: true,
    host: CardHost::AppWindow(42),
    right: 24,
    bottom: 24,
    width: 420,
    height: 320,
};
const NO_CARD: CardPlacement = CardPlacement {
    visible: false,
    ..CARD
};

struct Rig {
    dir: PathBuf,
    watch: WatchHandle,
}

impl Rig {
    /// A watcher that checks public sites without asking.
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("cs_cf_card_{name}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("dir");
        let helper = HelperLaunch {
            program: PathBuf::from(env!("CARGO_BIN_EXE_fake_verify_helper")),
            args: vec![
                "--mode".into(),
                "watch".into(),
                "--exchange".into(),
                dir.to_string_lossy().into_owned(),
            ],
        };
        let watch = spawn_watcher(WatchConfig {
            exchange: dir.clone().into(),
            allowed: AllowedHosts::default(),
            helper: Some(helper),
            passes: None,
        });
        watch.set_ask_first(false);
        Self { dir, watch }
    }

    fn ask(&self, id: &str, host: &str) {
        let text = format!("id={id}\nhost={host}\nurl=https://{host}/{id}\nmethod=GET\n");
        let waiting = self.dir.join(format!("request-{id}.tmp"));
        std::fs::write(&waiting, text).expect("write");
        std::fs::rename(waiting, self.request_file(id)).expect("rename");
    }

    fn request_file(&self, id: &str) -> PathBuf {
        self.dir.join(format!("request-{id}.txt"))
    }

    /// The provider stops waiting, as the sidecar does it.
    fn give_up(&self, id: &str) {
        std::fs::remove_file(self.request_file(id)).expect("request file");
    }

    fn next(&self) -> CloudflareEvent {
        self.watch.events.recv_timeout(LIMIT).expect("an event")
    }

    fn wait_until_shown(&self, id: &str) {
        while !matches!(self.next(), CloudflareEvent::Shown { id: shown, .. } if shown == id) {}
    }

    fn wait_until_running(&self, id: &str) {
        while !matches!(self.next(), CloudflareEvent::Checking { id: running, .. } if running == id)
        {
        }
    }

    fn file(&self, name: &str) -> String {
        let end = Instant::now() + LIMIT;
        while Instant::now() < end {
            if let Ok(text) = std::fs::read_to_string(self.dir.join(name)) {
                return text;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!("no {name}");
    }

    /// Long enough for the watcher to look at the folder several times.
    fn settle(&self) {
        std::thread::sleep(Duration::from_millis(400));
    }

    fn has(&self, name: &str) -> bool {
        Path::new(&self.dir).join(name).exists()
    }
}

impl Drop for Rig {
    fn drop(&mut self) {
        self.watch.stop();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

#[test]
fn a_new_site_is_checked_without_asking_but_a_private_name_is_not() {
    let rig = Rig::new("auto");
    rig.ask("r1", "new.test");
    assert!(matches!(rig.next(), CloudflareEvent::Verifying { id, .. } if id == "r1"));
    assert!(
        matches!(rig.next(), CloudflareEvent::Passed { id, too_late: false, .. } if id == "r1")
    );
    rig.ask("r2", "app.localhost");
    assert!(matches!(rig.next(), CloudflareEvent::NeedsPermission { id, .. } if id == "r2"));
}

#[test]
fn a_check_on_the_card_goes_on_after_the_search_gave_up() {
    let rig = Rig::new("late");
    rig.watch.place_card(CARD);
    rig.ask("seen-1", "site.test");
    rig.wait_until_shown("seen-1");
    rig.give_up("seen-1");
    rig.settle();
    assert!(!rig.has("cancel-seen-1.received"), "the check goes on");
    rig.watch.place_card(NO_CARD);
    assert_eq!(
        rig.next(),
        CloudflareEvent::Passed {
            host: "site.test".into(),
            id: "seen-1".into(),
            too_late: true,
        }
    );
    rig.settle();
    assert!(!rig.has("result-seen-1.txt"), "nobody reads that answer");
}

#[test]
fn a_check_nobody_saw_ends_with_its_search() {
    let rig = Rig::new("unseen");
    rig.ask("hold-1", "site.test");
    assert!(matches!(rig.next(), CloudflareEvent::Verifying { .. }));
    rig.give_up("hold-1");
    assert!(matches!(rig.next(), CloudflareEvent::Dismissed { id } if id == "hold-1"));
    assert!(rig.has("cancel-hold-1.received"));
}

#[test]
fn a_check_that_runs_out_of_sight_goes_on_after_the_search_gave_up() {
    let rig = Rig::new("running");
    rig.ask("run-1", "site.test");
    rig.wait_until_running("run-1");
    rig.give_up("run-1");
    rig.settle();
    assert!(!rig.has("cancel-run-1.received"), "the check goes on");
    rig.watch.place_card(NO_CARD);
    let passed = rig.next();
    assert!(
        matches!(&passed, CloudflareEvent::Passed { id, too_late: true, .. } if id == "run-1"),
        "{passed:?}"
    );
}

#[test]
fn the_viewer_is_not_asked_for_a_search_that_is_over() {
    let rig = Rig::new("forsaken");
    rig.ask("box-1", "site.test");
    rig.wait_until_running("box-1");
    rig.give_up("box-1");
    rig.settle();
    rig.watch.place_card(CARD);
    assert_eq!(
        rig.next(),
        CloudflareEvent::Dismissed { id: "box-1".into() }
    );
    assert!(rig.has("cancel-box-1.received"));
    rig.ask("run-2", "site.test");
    rig.wait_until_running("run-2");
}

#[test]
fn the_viewer_is_asked_while_another_search_waits_for_the_site() {
    let rig = Rig::new("shared");
    rig.ask("box-1", "site.test");
    rig.wait_until_running("box-1");
    rig.ask("hold-2", "site.test");
    rig.file("verify-hold-2.received");
    rig.give_up("box-1");
    rig.settle();
    rig.watch.place_card(CARD);
    let asked = rig.next();
    assert!(
        matches!(&asked, CloudflareEvent::NeedsInput { id, .. } if id == "box-1"),
        "{asked:?}"
    );
    assert!(!rig.has("cancel-box-1.received"));
}

#[test]
fn the_offer_to_load_a_page_again_reaches_the_app_and_its_yes_the_helper() {
    let rig = Rig::new("still");
    rig.ask("still-1", "site.test");
    rig.wait_until_shown("still-1");
    let offer = |is_still| CloudflareEvent::StandsStill {
        id: "still-1".into(),
        is_still,
    };
    assert_eq!(rig.next(), offer(true));
    rig.watch.load_again("still-1");
    assert_eq!(rig.next(), offer(false));
    rig.watch.load_again("gone");
    rig.settle();
    assert_eq!(rig.watch.events.try_iter().count(), 0, "no such check");
}

#[test]
fn a_check_shown_for_a_later_request_belongs_to_the_one_that_speaks_for_the_site() {
    let rig = Rig::new("speaker");
    rig.ask("hold-1", "site.test");
    assert!(matches!(rig.next(), CloudflareEvent::Verifying { .. }));
    rig.ask("seen-2", "site.test");
    rig.wait_until_shown("hold-1");
    rig.give_up("hold-1");
    rig.settle();
    assert!(!rig.has("cancel-hold-1.received"));
}

#[test]
fn a_skipped_site_is_left_alone_until_the_viewer_wants_the_sources_again() {
    let rig = Rig::new("skip");
    rig.ask("seen-1", "site.test");
    rig.wait_until_shown("seen-1");
    rig.watch.dismiss_check("seen-1");
    assert!(matches!(rig.next(), CloudflareEvent::Dismissed { .. }));
    rig.ask("again", "site.test");
    let answer = rig.file("result-again.txt");
    assert!(
        answer.contains("skipped") && answer.contains("retry=true"),
        "{answer}"
    );
    assert!(!rig.has("verify-again.received"));
    rig.ask("other", "other.test");
    rig.file("verify-other.received");
    rig.watch.forget_skipped();
    rig.ask("wanted", "site.test");
    rig.file("verify-wanted.received");
}

#[test]
fn a_failed_site_is_left_alone_and_a_retry_lifts_that() {
    let rig = Rig::new("failed");
    rig.ask("failed-first", "site.test");
    while !matches!(rig.next(), CloudflareEvent::Failed { .. }) {}
    rig.ask("again", "site.test");
    assert!(rig.file("result-again.txt").contains("skipped"));
    rig.watch.retry_check("failed-first");
    rig.file("present-app-retry-1.received");
    rig.ask("after", "site.test");
    rig.file("verify-after.received");
}

#[test]
fn a_site_that_refuses_the_check_is_said_so_and_not_asked_again() {
    let rig = Rig::new("refused");
    rig.ask("refused-first", "site.test");
    let failed = loop {
        let event = rig.next();
        if matches!(event, CloudflareEvent::Failed { .. }) {
            break event;
        }
    };
    assert_eq!(
        failed,
        CloudflareEvent::Failed {
            host: "site.test".into(),
            id: "refused-first".into(),
            reason: CHECK_REFUSED.into(),
            retry: false,
        }
    );
    // Neither the next search nor the viewer's Refresh brings its box back.
    rig.ask("again", "site.test");
    assert!(rig.file("result-again.txt").contains("retry=true"));
    rig.watch.forget_skipped();
    rig.ask("wanted", "site.test");
    rig.file("result-wanted.txt");
    rig.ask("other", "other.test");
    rig.file("verify-other.received");
    for id in ["again", "wanted"] {
        assert!(!rig.has(&format!("verify-{id}.received")), "{id}");
    }
}

#[test]
fn only_so_many_sites_wait_for_a_check() {
    let rig = Rig::new("many");
    for index in 0..10 {
        rig.ask(&format!("hold-{index}"), &format!("site{index}.test"));
        rig.file(&format!("verify-hold-{index}.received"));
    }
    rig.ask("hold-extra", "extra.test");
    assert!(rig.file("result-hold-extra.txt").contains("too many sites"));
    rig.ask("hold-same", "site3.test");
    rig.file("verify-hold-same.received");
}

#[test]
fn every_helper_knows_the_card_before_its_first_check() {
    let rig = Rig::new("card");
    rig.watch.place_card(CARD);
    rig.settle();
    assert!(!rig.has("commands.log"), "the card alone starts no helper");
    rig.ask("r1", "site.test");
    rig.file("verify-r1.received");
    rig.watch.park_helper_if_idle();
    rig.settle();
    rig.ask("r2", "site.test");
    rig.file("verify-r2.received");
    rig.settle();
    let card = "card\t1\t42\t24\t24\t420\t320\n";
    let expected = format!("{card}verify\tr1\n{card}verify\tr2\n");
    assert_eq!(rig.file("commands.log"), expected);
}

#[test]
fn every_event_wakes_the_ui() {
    let rig = Rig::new("wake");
    let wakes = Arc::new(AtomicUsize::new(0));
    let counted = Arc::clone(&wakes);
    rig.watch.wake_with(move || {
        counted.fetch_add(1, Ordering::SeqCst);
    });
    rig.ask("r1", "site.test");
    while !matches!(rig.next(), CloudflareEvent::Passed { .. }) {}
    rig.settle();
    assert!(wakes.load(Ordering::SeqCst) >= 2, "one for each event");
}

/// The switch works while the helper runs: it hears of it before its next check, and only then.
#[test]
fn a_running_helper_follows_the_switch_for_the_detailed_log_with_its_next_check() {
    let rig = Rig::new("log");
    rig.ask("run-1", "one.test");
    rig.wait_until_running("run-1");
    rig.watch.set_debug_logging(true);
    rig.settle();
    assert_eq!(rig.file("commands.log"), "verify\trun-1\n");
    for (id, host) in [("run-2", "two.test"), ("run-3", "three.test")] {
        rig.ask(id, host);
        rig.wait_until_running(id);
    }
    rig.watch.set_debug_logging(false);
    rig.ask("run-4", "four.test");
    rig.wait_until_running("run-4");
    let expected = "verify\trun-1\nlog\t1\nverify\trun-2\nverify\trun-3\nlog\t0\nverify\trun-4\n";
    assert_eq!(rig.file("commands.log"), expected);
}

/// Searches give up at the very moment their checks pass: every check still ends exactly once.
#[test]
fn race_giving_up_against_passing_ends_every_check_once() {
    const SITES: usize = 8;
    let rig = Rig::new("race");
    for round in 0..6 {
        rig.watch.place_card(CARD);
        let ids: Vec<String> = (0..SITES)
            .map(|site| format!("seen-{round}-{site}"))
            .collect();
        for (site, id) in ids.iter().enumerate() {
            rig.ask(id, &format!("site{site}.test"));
            rig.file(&format!("verify-{id}.received"));
        }
        std::thread::scope(|scope| {
            for (index, id) in ids.iter().enumerate() {
                let file = rig.request_file(id);
                scope.spawn(move || {
                    let step = u64::try_from(index).expect("small");
                    std::thread::sleep(Duration::from_millis(step * 12));
                    let _ = std::fs::remove_file(file);
                });
            }
            rig.watch.place_card(NO_CARD);
        });
        let mut ends: HashMap<String, usize> = HashMap::new();
        while ends.len() < SITES {
            match rig.next() {
                CloudflareEvent::Passed { id, .. } | CloudflareEvent::Dismissed { id } => {
                    *ends.entry(id).or_default() += 1;
                }
                CloudflareEvent::Failed { id, reason, .. } => panic!("{id} failed: {reason}"),
                _ => {}
            }
        }
        rig.settle();
        let extra = rig.watch.events.try_iter().count();
        assert_eq!(extra, 0, "round {round}: nothing after the end");
        assert!(
            ends.values().all(|times| *times == 1),
            "round {round}: {ends:?}"
        );
    }
}

/// Searches give up at the very moment the boxes of their checks appear: every site either ends
/// there or asks the viewer, never both, and every check still ends exactly once.
#[test]
fn race_giving_up_against_a_box_never_asks_for_a_check_that_ended() {
    const SITES: usize = 8;
    let rig = Rig::new("box_race");
    for round in 0..6 {
        rig.watch.place_card(NO_CARD);
        let ids: Vec<String> = (0..SITES)
            .map(|site| format!("box-{round}-{site}"))
            .collect();
        for (site, id) in ids.iter().enumerate() {
            rig.ask(id, &format!("site{site}.test"));
            rig.wait_until_running(id);
        }
        std::thread::scope(|scope| {
            for (index, id) in ids.iter().enumerate() {
                let file = rig.request_file(id);
                scope.spawn(move || {
                    let step = u64::try_from(index).expect("small");
                    std::thread::sleep(Duration::from_millis(step * 12));
                    let _ = std::fs::remove_file(file);
                });
            }
            std::thread::sleep(Duration::from_millis(45));
            rig.watch.place_card(CARD);
        });
        rig.settle();
        rig.watch.place_card(NO_CARD);
        let mut ended = std::collections::HashSet::new();
        while ended.len() < SITES {
            match rig.next() {
                CloudflareEvent::NeedsInput { id, .. } => {
                    assert!(
                        !ended.contains(&id),
                        "round {round}: {id} asks after its end"
                    );
                }
                CloudflareEvent::Passed { id, .. } | CloudflareEvent::Dismissed { id } => {
                    assert!(ended.insert(id), "round {round}: ended twice");
                }
                CloudflareEvent::Failed { id, reason, .. } => panic!("{id} failed: {reason}"),
                _ => {}
            }
        }
        rig.settle();
        assert_eq!(rig.watch.events.try_iter().count(), 0, "round {round}");
    }
}
