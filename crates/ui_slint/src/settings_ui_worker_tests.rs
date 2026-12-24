use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::Arc;
use std::thread;

use core_model::{PageCommand, PageEvent, SettingsUiFrame, SettingsUiOpenSpec};

use super::*;

/// A plugin that answers from a script and notes what it was asked.
#[derive(Default)]
struct ScriptedPlugin {
    /// Answers for every call after `open`, in order; then it stays as it is.
    answers: Mutex<VecDeque<Answer>>,
    asked: Mutex<Vec<String>>,
    /// Lets go of the app's end of the channel once the script is over.
    app: Mutex<Option<Sender<SettingsUiInput>>>,
    opens_nothing: bool,
    is_dirty_at_the_end: bool,
    /// What its web pages will tell, one after the other.
    page_news: Mutex<VecDeque<Vec<PageEvent>>>,
}

impl ScriptedPlugin {
    fn with(answers: impl IntoIterator<Item = Answer>) -> Self {
        Self {
            answers: Mutex::new(answers.into_iter().collect()),
            ..Self::default()
        }
    }

    fn next(&self, asked: String) -> Answer {
        self.asked.lock().expect("lock").push(asked);
        let answer = self.answers.lock().expect("lock").pop_front();
        answer.unwrap_or_else(|| {
            self.app.lock().expect("lock").take();
            Ok(resting())
        })
    }

    fn asked(&self) -> Vec<String> {
        let asked = self.asked.lock().expect("lock").clone();
        asked.into_iter().filter(|what| what != "poll").collect()
    }
}

impl SettingsUiCalls for ScriptedPlugin {
    fn open(&self) -> Answer {
        self.asked.lock().expect("lock").push("open".to_owned());
        if self.opens_nothing {
            return Ok(SettingsUiUpdate::default());
        }
        Ok(picture(0))
    }
    fn input(&self, session_id: &str, input: &SettingsUiInput) -> Answer {
        assert_eq!(session_id, "ui-1");
        self.next(format!("{input:?}"))
    }
    fn poll(&self, session_id: &str) -> Answer {
        assert_eq!(session_id, "ui-1");
        self.next("poll".to_owned())
    }
    fn close(&self, _: &str) -> Answer {
        self.asked.lock().expect("lock").push("close".to_owned());
        Ok(SettingsUiUpdate {
            dirty: self.is_dirty_at_the_end,
            ..SettingsUiUpdate::default()
        })
    }
    fn reload(&self) {
        self.asked.lock().expect("lock").push("reload".to_owned());
    }
    fn browse(&self, commands: Vec<PageCommand>) {
        let mut asked = self.asked.lock().expect("lock");
        asked.extend(commands.iter().map(|command| format!("{command:?}")));
    }
    fn page_events(&self) -> Vec<PageEvent> {
        let next = self.page_news.lock().expect("lock").pop_front();
        next.unwrap_or_default()
    }
}

/// An open window that looks as before.
fn resting() -> SettingsUiUpdate {
    SettingsUiUpdate {
        session_id: "ui-1".to_owned(),
        mode: SettingsUiMode::Compose,
        open: true,
        // Polls again at once, so that the tests do not wait.
        has_more_frames: true,
        ..SettingsUiUpdate::default()
    }
}

fn picture(shade: u8) -> SettingsUiUpdate {
    let frame = SettingsUiFrame {
        x: 0,
        y: 0,
        width: 1,
        height: 1,
        rgba: vec![shade; 4],
    };
    SettingsUiUpdate {
        frame: Some(frame),
        ..resting()
    }
}

fn waiting() -> SettingsUiUpdate {
    SettingsUiUpdate {
        mode: SettingsUiMode::Waiting,
        ..resting()
    }
}

fn ended(dirty: bool, restart: bool) -> SettingsUiUpdate {
    SettingsUiUpdate {
        open: false,
        mode: SettingsUiMode::None,
        dirty,
        restart,
        ..resting()
    }
}

/// Runs `plugin` with `inputs` already waiting and returns what was shown.
fn shown_by(
    plugin: &ScriptedPlugin,
    inputs: impl IntoIterator<Item = SettingsUiInput>,
) -> Vec<Answer> {
    let (app, waiting) = mpsc::channel();
    for input in inputs {
        app.send(input).expect("the receiver is here");
    }
    *plugin.app.lock().expect("lock") = Some(app);
    let shown = Mutex::new(Vec::new());
    run_session(plugin, &Mutex::new(()), &waiting, &|answer| {
        shown.lock().expect("lock").push(answer);
    });
    shown.into_inner().expect("lock")
}

fn text(typed: &str) -> SettingsUiInput {
    SettingsUiInput::Text(typed.to_owned())
}

fn at(x: f32) -> SettingsUiInput {
    SettingsUiInput::PointerMove { x, y: 0.0 }
}

#[test]
fn input_reaches_the_plugin_in_the_order_it_was_made() {
    let plugin = ScriptedPlugin::default();
    shown_by(&plugin, ["a", "b", "c"].map(text));
    let expected = ["open", "Text(\"a\")", "Text(\"b\")", "Text(\"c\")", "close"];
    assert_eq!(plugin.asked(), expected);
}

#[test]
fn of_moves_and_sizes_that_follow_each_other_only_the_last_counts() {
    let size = |width| {
        SettingsUiInput::Resize(SettingsUiOpenSpec {
            width,
            ..SettingsUiOpenSpec::default()
        })
    };
    let waiting = [
        at(2.0),
        at(3.0),
        text("a"),
        at(4.0),
        size(10),
        size(20),
        at(5.0),
    ];
    let kept = without_passed_moves(at(1.0), waiting.into_iter());
    assert_eq!(kept, [at(3.0), text("a"), at(4.0), size(20), at(5.0)]);
}

/// The plugin's web pages are another program's: its orders go there and never to the window, and
/// what happens in the pages is the plugin's to know, before the viewer's next click.
#[test]
fn web_pages_and_the_plugin_talk_to_each_other() {
    let ordering = |page| SettingsUiUpdate {
        pages: vec![PageCommand::Close { page }],
        ..picture(1)
    };
    let started = PageEvent::Started {
        page: 1,
        url: "https://site.test/".to_owned(),
    };
    let plugin = ScriptedPlugin {
        page_news: Mutex::new(VecDeque::from([vec![started]])),
        ..ScriptedPlugin::with([Ok(picture(1)), Ok(ordering(1)), Ok(ordering(2))])
    };
    let shown = shown_by(&plugin, [text("while opening"), text("a")]);
    assert!(shown.iter().flatten().all(|update| update.pages.is_empty()));
    assert_eq!(
        plugin.asked(),
        [
            "open",
            "Text(\"while opening\")",
            "Pages([PageEvent::Started(page Some(1))])",
            "PageCommand::Close(page Some(1))",
            "Text(\"a\")",
            "PageCommand::Close(page Some(2))",
            "close",
        ]
    );
}

#[test]
fn a_page_that_never_stops_talking_holds_up_neither_clicks_nor_the_end() {
    let progress = PageEvent::Progress {
        page: 1,
        percent: 10,
    };
    let plugin = ScriptedPlugin {
        page_news: Mutex::new(std::iter::repeat_n(vec![progress], 500).collect()),
        ..ScriptedPlugin::with([Ok(picture(1)), Ok(picture(2)), Ok(picture(3))])
    };
    shown_by(&plugin, [text("while opening"), text("a")]);
    let asked = plugin.asked();
    let after = |what: &str| asked.iter().position(|it| it == what);
    assert_eq!(after("Text(\"a\")"), Some(3), "{asked:?}");
    // Closing has its turn right after the plugin's last answer, too.
    assert!(asked.len() < 10, "{} calls until the end", asked.len());
}

#[test]
fn only_what_is_new_is_shown() {
    let toast = SettingsUiUpdate {
        toast: Some("Saved".to_owned()),
        ..resting()
    };
    let script = [resting(), resting(), toast.clone(), resting(), picture(7)];
    let plugin = ScriptedPlugin::with(script.map(Ok));
    assert_eq!(
        shown_by(&plugin, []),
        [Ok(picture(0)), Ok(toast), Ok(picture(7))]
    );
}

#[test]
fn a_short_pause_between_two_windows_shows_nothing_of_the_app() {
    let short = [waiting(), waiting(), picture(1)];
    let plugin = ScriptedPlugin::with(short.map(Ok));
    assert_eq!(shown_by(&plugin, []), [Ok(picture(0)), Ok(picture(1))]);

    let long = std::iter::repeat_with(waiting).take(8).chain([picture(1)]);
    let plugin = ScriptedPlugin::with(long.map(Ok));
    let expected = [Ok(picture(0)), Ok(waiting()), Ok(picture(1))];
    assert_eq!(shown_by(&plugin, []), expected);
}

#[test]
fn a_failure_is_shown_last_and_ends_the_session() {
    let plugin = ScriptedPlugin::with([Err("the plugin crashed".to_owned())]);
    let shown = shown_by(&plugin, [text("a"), text("b")]);
    assert_eq!(
        shown,
        [Ok(picture(0)), Err("the plugin crashed".to_owned())]
    );
    assert_eq!(plugin.asked(), ["open", "Text(\"a\")"]);
}

#[test]
fn a_plugin_without_settings_ends_at_once() {
    let plugin = ScriptedPlugin {
        opens_nothing: true,
        ..ScriptedPlugin::default()
    };
    let shown = shown_by(&plugin, [text("a")]);
    assert_eq!(shown, [Ok(SettingsUiUpdate::default())]);
    assert_eq!(plugin.asked(), ["open"]);
}

#[test]
fn the_plugin_is_loaded_anew_when_the_viewer_changed_something_or_it_asks_for_it() {
    let is_reloaded = |plugin: ScriptedPlugin, inputs: Vec<SettingsUiInput>| {
        shown_by(&plugin, inputs);
        plugin.asked().contains(&"reload".to_owned())
    };
    let dirty = || ScriptedPlugin {
        is_dirty_at_the_end: true,
        ..ScriptedPlugin::default()
    };
    assert!(is_reloaded(dirty(), vec![text("a")]));
    assert!(!is_reloaded(dirty(), vec![at(1.0), SettingsUiInput::Back]));
    let saved = ScriptedPlugin::with([Ok(ended(true, false))]);
    assert!(is_reloaded(saved, vec![text("a")]));
    let restarted = ScriptedPlugin::with([Ok(ended(false, true))]);
    assert!(is_reloaded(restarted, vec![]));
    assert!(!is_reloaded(ScriptedPlugin::default(), vec![text("a")]));
}

#[test]
fn a_session_nobody_waits_for_any_more_is_not_opened() {
    let plugin = ScriptedPlugin::default();
    let (app, inputs) = mpsc::channel();
    drop(app);
    run_session(&plugin, &Mutex::new(()), &inputs, &|_| {
        panic!("nothing to show")
    });
    assert!(plugin.asked().is_empty());
}

/// A plugin that notices when it is loaded anew or opened while its settings are still open.
#[derive(Default)]
struct WatchfulPlugin {
    is_open: AtomicBool,
    clashes: AtomicUsize,
    reloads: AtomicUsize,
}

impl SettingsUiCalls for Arc<WatchfulPlugin> {
    fn open(&self) -> Answer {
        if self.is_open.swap(true, Ordering::SeqCst) {
            self.clashes.fetch_add(1, Ordering::SeqCst);
        }
        thread::yield_now();
        Ok(resting())
    }
    fn input(&self, _: &str, _: &SettingsUiInput) -> Answer {
        thread::yield_now();
        Ok(resting())
    }
    fn poll(&self, _: &str) -> Answer {
        Ok(resting())
    }
    fn close(&self, _: &str) -> Answer {
        self.is_open.store(false, Ordering::SeqCst);
        Ok(SettingsUiUpdate {
            dirty: true,
            ..SettingsUiUpdate::default()
        })
    }
    fn browse(&self, _: Vec<PageCommand>) {}
    fn page_events(&self) -> Vec<PageEvent> {
        Vec::new()
    }
    fn reload(&self) {
        for _ in 0..20 {
            if self.is_open.load(Ordering::SeqCst) {
                self.clashes.fetch_add(1, Ordering::SeqCst);
            }
            thread::yield_now();
        }
        self.reloads.fetch_add(1, Ordering::SeqCst);
    }
}

/// The viewer opens, clicks and closes a plugin's settings over and over; every session has a
/// thread of its own. Without the turn, one opens while another still loads the plugin anew.
#[test]
fn race_a_plugin_is_never_loaded_anew_under_its_open_settings() {
    const SESSIONS: usize = 200;
    let plugin = Arc::new(WatchfulPlugin::default());
    let turn = Arc::new(Mutex::new(()));
    let threads: Vec<_> = (0..SESSIONS)
        .map(|_| {
            let (app, inputs) = mpsc::channel();
            app.send(text("a")).expect("the receiver is here");
            let (plugin, turn) = (Arc::clone(&plugin), Arc::clone(&turn));
            let session = thread::spawn(move || run_session(&plugin, &turn, &inputs, &|_| ()));
            drop(app);
            session
        })
        .collect();
    for session in threads {
        session.join().expect("a session ends by itself");
    }
    assert_eq!(plugin.clashes.load(Ordering::SeqCst), 0);
    assert_eq!(plugin.reloads.load(Ordering::SeqCst), SESSIONS);
}

/// Typing from one thread while the plugin answers slowly from another: nothing is lost or swapped.
#[test]
fn race_typing_faster_than_the_plugin_answers_loses_nothing() {
    const LETTERS: usize = 2_000;
    let plugin = Arc::new(ScriptedPlugin::default());
    let (app, inputs) = mpsc::channel();
    let typist = thread::spawn(move || {
        for index in 0..LETTERS {
            let _ = app.send(text(&index.to_string()));
            if index % 64 == 0 {
                thread::yield_now();
            }
        }
    });
    run_session(plugin.as_ref(), &Mutex::new(()), &inputs, &|_| ());
    typist.join().expect("typist");
    let typed: Vec<String> = plugin
        .asked()
        .into_iter()
        .filter(|what| what.starts_with("Text"))
        .collect();
    let expected: Vec<String> = (0..LETTERS)
        .map(|index| format!("Text(\"{index}\")"))
        .collect();
    assert_eq!(typed, expected);
}
