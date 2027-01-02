//! Race test (RULES section 9): in which order one round of the watcher takes things up.

use std::path::{Path, PathBuf};

use super::*;
use crate::exchange::parse_request;

const ROUNDS: u64 = 300;
/// Files in the folder that is looked at first, so that a round is long enough for both to arrive
/// in the middle of it.
const OTHER_FILES: usize = 1_000;

/// The plugins' two folders; the requests come from the second.
struct Folders {
    root: PathBuf,
    asks_in: PathBuf,
}

impl Folders {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!("cs_cf_order_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let asks_in = root.join("trusted");
        std::fs::create_dir_all(root.join("untrusted")).expect("dir");
        std::fs::create_dir_all(&asks_in).expect("dir");
        for file in 0..OTHER_FILES {
            std::fs::write(root.join(format!("untrusted/page-{file}.txt")), "").expect("file");
        }
        Self { root, asks_in }
    }

    fn exchange(&self) -> ExchangeFolders {
        ExchangeFolders::new(self.root.join("untrusted"), Some(self.asks_in.clone()))
    }
}

impl Drop for Folders {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

/// The viewer wants every site tried again, and a plugin asks for one right after.
fn want_and_ask(commands: &Sender<ViewerAction>, written: &Path, request: &Path, after: Duration) {
    let begin = Instant::now() + after;
    while Instant::now() < begin {
        std::hint::spin_loop();
    }
    commands.send(ViewerAction::ForgetSkipped).expect("sent");
    std::fs::rename(written, request).expect("asked");
}

/// Race: a skipped site is wanted again and asked for right after, while the watcher is somewhere in
/// its round. However that falls, the request meets a site that is no longer skipped. Fails when a
/// round looks for requests only after it took up what the viewer did: both can arrive in between.
#[test]
fn a_request_that_follows_the_viewers_action_meets_what_it_changed() {
    let folders = Folders::new();
    let allowed = AllowedHosts::default();
    allowed.set_ask_first(false);
    let (events_tx, _events) = mpsc::channel();
    let (commands, commands_rx) = mpsc::channel();
    let (_statuses_tx, statuses) = mpsc::channel();
    let mut watcher = Watcher::for_tests(folders.exchange(), allowed, &events_tx, None);
    let file = |name: String| folders.asks_in.join(name);
    for round in 0..ROUNDS {
        let text = format!("id=r{round}\nhost=site.test\nurl=https://site.test/\nmethod=GET\n");
        let origin = parse_request(&text).and_then(|request| request.origin_key());
        let origin = origin.expect("an origin");
        watcher.skipped.skip(&origin, Instant::now());
        let (written, request) = (
            file("next.tmp".into()),
            file(format!("request-r{round}.txt")),
        );
        std::fs::write(&written, text).expect("written");
        let after = Duration::from_micros(round * 7);
        let answer = thread::scope(|scope| {
            scope.spawn(|| want_and_ask(&commands, &written, &request, after));
            loop {
                watcher.tick(&commands_rx, &statuses);
                if let Ok(answer) = std::fs::read_to_string(file(format!("result-r{round}.txt"))) {
                    break answer;
                }
            }
        });
        assert!(!answer.contains("skipped"), "round {round}: {answer}");
    }
}
