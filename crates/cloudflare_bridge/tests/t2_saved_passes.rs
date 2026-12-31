//! T2: saved Cloudflare passes end to end. The real watcher thread, a scripted helper process that passes
//! every check and reports the pass, a real exchange folder and a real pass folder.
#![allow(clippy::expect_used, clippy::indexing_slicing, clippy::panic)] // test code: failing fast is the point

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use cloudflare_bridge::{
    spawn_watcher, AllowedHosts, HelperLaunch, SavedPasses, WatchConfig, WatchHandle,
};

/// How long a wait for the watcher (polling every 250 ms) may take before the test fails.
const PATIENCE: Duration = Duration::from_secs(5);

/// How long to watch for an answer that must not come (six watcher polls).
const ABSENCE: Duration = Duration::from_millis(1_500);

struct Rig {
    root: PathBuf,
}

impl Rig {
    fn new(name: &str) -> Self {
        let root = std::env::temp_dir().join(format!("cs_cf_saved_{name}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("exchange")).expect("exchange");
        Self { root }
    }

    fn exchange(&self) -> PathBuf {
        self.root.join("exchange")
    }

    fn passes(&self) -> PathBuf {
        self.root.join("passes")
    }

    fn start(&self, allowed: &[&str]) -> WatchHandle {
        spawn_watcher(WatchConfig {
            exchange: self.exchange().into(),
            allowed: AllowedHosts::new(allowed.iter().map(|host| (*host).to_owned())),
            helper: Some(fake_helper(&self.exchange())),
            passes: Some(SavedPasses::on_disk(self.passes()).expect("pass folder")),
        })
    }

    fn ask(&self, id: &str, host: &str, extra: &str) {
        let dir = self.exchange();
        let text =
            format!("id={id}\nhost={host}\nurl=https://{host}/api/{id}\nmethod=GET\n{extra}");
        std::fs::write(dir.join(format!("request-{id}.tmp")), text).expect("write");
        std::fs::rename(
            dir.join(format!("request-{id}.tmp")),
            dir.join(format!("request-{id}.txt")),
        )
        .expect("publish");
    }

    fn answer(&self, id: &str) -> String {
        wait_for(|| std::fs::read_to_string(self.exchange().join(format!("result-{id}.txt"))).ok())
            .unwrap_or_else(|| panic!("no answer for {id}"))
    }

    /// What the sidecar does once it has its answer: removes its request and the answer.
    fn finish(&self, id: &str) {
        for name in [format!("request-{id}.txt"), format!("result-{id}.txt")] {
            let _ = std::fs::remove_file(self.exchange().join(name));
        }
    }

    fn reached_helper(&self, id: &str) -> bool {
        self.exchange()
            .join(format!("verify-{id}.received"))
            .exists()
            || self
                .exchange()
                .join(format!("present-{id}.received"))
                .exists()
    }

    /// Asks for a hidden page at `url` and returns the pass the helper was given for it.
    fn page_pass(&self, id: &str, url: &str) -> String {
        let dir = self.exchange();
        let pending = dir.join(format!("resolve-{id}.tmp"));
        let text = format!("id={id}\nurl={url}\nmethod=GET\ninterceptUrl=\\.m3u8\n");
        std::fs::write(&pending, text).expect("write");
        std::fs::rename(&pending, pending.with_extension("txt")).expect("publish");
        wait_for(|| std::fs::read_to_string(dir.join(format!("resolve-{id}.received"))).ok())
            .unwrap_or_else(|| panic!("page {id} never reached the helper"))
    }

    /// Waits until the watcher has kept a pass for `scope_file`.
    fn wait_kept(&self, scope_file: &str) {
        let path = self.passes().join(scope_file);
        wait_for(|| path.exists().then_some(())).unwrap_or_else(|| panic!("{scope_file} not kept"));
    }
}

impl Drop for Rig {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn wait_for<T>(probe: impl FnMut() -> Option<T>) -> Option<T> {
    wait_up_to(PATIENCE, probe)
}

fn wait_up_to<T>(limit: Duration, mut probe: impl FnMut() -> Option<T>) -> Option<T> {
    let started = Instant::now();
    while started.elapsed() < limit {
        if let Some(found) = probe() {
            return Some(found);
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    None
}

/// A helper that passes every check at once: it answers the sidecar's file and reports the pass. Hosts
/// under `solo.test` get a host-only clearance, others one for `.site.test`.
fn fake_helper(dir: &Path) -> HelperLaunch {
    HelperLaunch {
        program: PathBuf::from(env!("CARGO_BIN_EXE_fake_verify_helper")),
        args: vec![
            "--mode".into(),
            "saved-passes".into(),
            "--exchange".into(),
            dir.to_string_lossy().into_owned(),
        ],
    }
}

fn pass_id(answer: &str) -> String {
    answer
        .lines()
        .find_map(|line| line.strip_prefix("pass="))
        .unwrap_or_else(|| panic!("not a saved answer: {answer}"))
        .to_owned()
}

#[test]
fn a_checked_site_s_pass_answers_its_sibling_host_without_a_window() {
    let rig = Rig::new("sibling");
    let watch = rig.start(&["www.site.test"]);
    rig.ask("r1", "www.site.test", "");
    assert!(rig.answer("r1").starts_with("ok=true"));
    rig.wait_kept("domain-site.test.json");
    rig.ask("r2", "api.site.test", "");
    let answer = rig.answer("r2");
    assert!(answer.contains("source=saved\n"), "{answer}");
    assert!(
        answer.contains("cookie=cf_clearance=clear-value\n"),
        "{answer}"
    );
    assert!(
        answer.contains("cookie=sess=session-value\n"),
        "same run: {answer}"
    );
    assert!(answer.contains("validUntil="), "{answer}");
    assert!(!rig.reached_helper("r2"));
    drop(watch);
}

#[test]
fn a_pass_survives_a_restart_without_its_session_cookies() {
    let rig = Rig::new("restart");
    let first = rig.start(&["www.site.test"]);
    rig.ask("r1", "www.site.test", "");
    rig.answer("r1");
    rig.wait_kept("domain-site.test.json");
    drop(first);
    let second = rig.start(&["www.site.test"]);
    rig.ask("r2", "www.site.test", "");
    let answer = rig.answer("r2");
    assert!(answer.contains("source=saved\n"), "{answer}");
    assert!(
        answer.contains("cookie=cf_clearance=clear-value\n"),
        "{answer}"
    );
    assert!(
        !answer.contains("sess="),
        "a session cookie ends with its run: {answer}"
    );
    assert!(!rig.reached_helper("r2"));
    drop(second);
}

#[test]
fn a_host_only_pass_is_not_shared_with_another_host() {
    let rig = Rig::new("host_only");
    let watch = rig.start(&["solo.test"]);
    rig.ask("r1", "www.solo.test", "");
    rig.answer("r1");
    rig.wait_kept("host-www.solo.test.json");
    rig.ask("r2", "api.solo.test", "");
    rig.answer("r2");
    assert!(
        rig.reached_helper("r2"),
        "the clearance was set for www only"
    );
    rig.ask("r3", "www.solo.test", "");
    assert!(rig.answer("r3").contains("source=saved"));
    drop(watch);
}

#[test]
fn a_refused_pass_opens_the_window_and_is_never_handed_out_again() {
    let rig = Rig::new("refused");
    let watch = rig.start(&["site.test"]);
    rig.ask("r1", "www.site.test", "");
    rig.answer("r1");
    rig.wait_kept("domain-site.test.json");
    rig.ask("r2", "www.site.test", "");
    let refused = pass_id(&rig.answer("r2"));
    rig.ask("r3", "www.site.test", &format!("rejected={refused}\n"));
    rig.answer("r3");
    assert!(rig.reached_helper("r3"), "checked again in the window");
    for id in ["r4", "r5", "r6"] {
        rig.ask(id, "api.site.test", "");
        let answer = rig.answer(id);
        assert!(!answer.contains("source=saved"), "{id}: {answer}");
        assert!(rig.reached_helper(id), "{id}");
    }
    drop(watch);
}

#[test]
fn a_browser_only_origin_and_a_viewer_retry_go_to_the_window() {
    let rig = Rig::new("browser_only");
    let watch = rig.start(&["www.site.test"]);
    rig.ask("r1", "www.site.test", "");
    rig.answer("r1");
    rig.wait_kept("domain-site.test.json");
    rig.ask("r2", "www.site.test", "need=browser\n");
    assert!(!rig.answer("r2").contains("source=saved"));
    assert!(rig.reached_helper("r2"));
    drop(watch);
}

#[test]
fn a_pass_for_a_site_that_is_no_longer_allowed_is_not_used() {
    let rig = Rig::new("not_allowed");
    let first = rig.start(&["www.site.test"]);
    rig.ask("r1", "www.site.test", "");
    rig.answer("r1");
    rig.wait_kept("domain-site.test.json");
    drop(first);
    rig.finish("r1");
    let second = rig.start(&[]);
    rig.ask("r2", "www.site.test", "");
    let early = wait_up_to(ABSENCE, || {
        std::fs::read_to_string(rig.exchange().join("result-r2.txt")).ok()
    });
    assert!(
        early.is_none(),
        "not answered from the pass: the viewer is asked first: {early:?}"
    );
    drop(second);
}

const STRESS_HOSTS: [&str; 3] = ["a.site.test", "b.site.test", "c.site.test"];

/// `plugins` threads each ask `asks` times, round-robin over the hosts, all at once.
fn ask_from_many_plugins(
    rig: &Arc<Rig>,
    plugins: usize,
    asks: usize,
) -> Vec<(String, &'static str)> {
    let threads: Vec<_> = (0..plugins)
        .map(|plugin| {
            let rig = Arc::clone(rig);
            std::thread::spawn(move || {
                (0..asks)
                    .map(|ask| {
                        let host = STRESS_HOSTS[(plugin + ask) % STRESS_HOSTS.len()];
                        let id = format!("p{plugin}-{ask}");
                        rig.ask(&id, host, "");
                        (id, host)
                    })
                    .collect::<Vec<_>>()
            })
        })
        .collect();
    threads
        .into_iter()
        .flat_map(|plugin| plugin.join().expect("plugin"))
        .collect()
}

/// T2 race: eight "plugin processes" ask about three hosts of one checked site at once. Every request gets
/// exactly one answer, each answer comes from the saved pass or the window (never both, never neither), and
/// each host gets the pass exactly up to the re-ask limit within the guard's window.
#[test]
fn many_plugins_asking_at_once_each_get_one_answer_and_the_guard_holds() {
    const REASK_LIMIT: usize = 4; // reask_guard::REASK_LIMIT
    let rig = Arc::new(Rig::new("stress"));
    let watch = rig.start(&["site.test"]);
    rig.ask("warm", "www.site.test", "");
    rig.answer("warm");
    rig.wait_kept("domain-site.test.json");
    let started = Instant::now();
    let asked = ask_from_many_plugins(&rig, 8, 12);
    let mut saved_per_host: HashMap<&str, usize> = HashMap::new();
    for (id, host) in &asked {
        let saved = rig.answer(id).contains("source=saved");
        assert_ne!(
            saved,
            rig.reached_helper(id),
            "{id}: exactly one of pass or window"
        );
        *saved_per_host.entry(host).or_default() += usize::from(saved);
    }
    assert!(
        started.elapsed() < Duration::from_secs(10),
        "inside one guard window"
    );
    for host in STRESS_HOSTS {
        assert_eq!(
            saved_per_host.get(host).copied().unwrap_or(0),
            REASK_LIMIT,
            "{host}"
        );
    }
    drop(watch);
}

#[test]
fn a_hidden_page_opens_with_its_site_s_clearance_and_nothing_else() {
    let rig = Rig::new("page");
    let watch = rig.start(&["www.site.test"]);
    assert_eq!(
        rig.page_pass("early", "https://www.site.test/e"),
        "",
        "nobody passed the check yet"
    );
    rig.ask("r1", "www.site.test", "");
    rig.answer("r1");
    rig.wait_kept("domain-site.test.json");
    let given = rig.page_pass("p1", "https://embed.site.test/e/1");
    let expected = "cf_clearance clear-value .site.test / 1 1 ";
    assert!(
        given.starts_with(expected) && !given.contains("session-value"),
        "the site's other cookies stay with the check: {given}"
    );
    assert_eq!(rig.page_pass("p2", "https://other.test/e/1"), "");
    drop(watch);
}

/// Checks are passed while hidden pages are asked for from several threads: a page may miss a pass that
/// is not kept yet, but never opens with another site's.
#[test]
fn race_pages_never_open_with_the_pass_of_another_site() {
    let rig = Arc::new(Rig::new("page_race"));
    let watch = rig.start(&["www.site.test", "www.solo.test"]);
    rig.ask("r1", "www.site.test", "");
    let workers: Vec<_> = (0..6)
        .map(|worker| {
            let rig = Arc::clone(&rig);
            std::thread::spawn(move || ask_for_pages(&rig, worker))
        })
        .collect();
    for worker in workers {
        worker.join().expect("worker");
    }
    rig.wait_kept("host-www.solo.test.json");
    let last = rig.page_pass("last", "https://www.solo.test/e");
    assert!(last.contains(" www.solo.test "), "{last}");
    drop(watch);
}

fn ask_for_pages(rig: &Rig, worker: usize) {
    let sites = [
        ("www.solo.test", " www.solo.test "),
        ("embed.site.test", " .site.test "),
        ("other.test", "never"),
    ];
    for round in 0..8 {
        if worker == 0 && round == 3 {
            rig.ask("r2", "www.solo.test", "");
        }
        let (host, scope) = sites[(worker + round) % sites.len()];
        let id = format!("p{worker}-{round}");
        let given = rig.page_pass(&id, &format!("https://{host}/{id}"));
        assert!(given.is_empty() || given.contains(scope), "{host}: {given}");
    }
}
