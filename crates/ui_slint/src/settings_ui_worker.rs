//! Drives one plugin's own settings screen from a thread of its own: opens it, brings clicks and
//! keys to it one after the other in the order they were made, asks for new pictures in between,
//! and closes it when the app lets go of its end of the input channel.
//!
//! The sessions of one plugin take turns: the next one opens only once the last one is closed and
//! the plugin it changed is loaded anew, so that no plugin is reloaded under its open settings.

use std::sync::mpsc::{Receiver, RecvTimeoutError, TryRecvError};
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use core_model::{SettingsUiInput, SettingsUiMode, SettingsUiUpdate};

/// How long to wait for input before the next picture while something moves.
const MOVING: Duration = Duration::from_millis(16);
/// The same while a plugin shows nothing yet.
const WAITING: Duration = Duration::from_millis(30);
/// The same while nothing moves: a plugin may still show something new, e.g. from the network.
const RESTING: Duration = Duration::from_millis(150);
/// Plugins close one window and open the next. For so many looks the last picture stays, because
/// without it the app would shine through for a moment.
const LOOKS_BEFORE_HIDING: u32 = 4;

pub(crate) type Answer = Result<SettingsUiUpdate, String>;

/// What a session asks of the plugin.
pub(crate) trait SettingsUiCalls {
    fn open(&self) -> Answer;
    fn input(&self, session_id: &str, input: &SettingsUiInput) -> Answer;
    fn poll(&self, session_id: &str) -> Answer;
    fn close(&self, session_id: &str) -> Answer;
    /// Loads the plugin anew, after its settings changed or it asked for the app to start again.
    fn reload(&self);
}

/// Runs a session until the plugin closes its last window, `inputs` is let go of, or a call fails.
/// `show` gets every answer that has something new in it, a failure as the last one.
pub(crate) fn run_session(
    calls: &dyn SettingsUiCalls,
    turn: &Mutex<()>,
    inputs: &Receiver<SettingsUiInput>,
    show: &dyn Fn(Answer),
) {
    let _turn = turn.lock().unwrap_or_else(PoisonError::into_inner);
    let early = match inputs.try_recv() {
        Err(TryRecvError::Disconnected) => return,
        Err(TryRecvError::Empty) => None,
        Ok(input) => Some(input),
    };
    let mut session = Session::default();
    session.take(calls.open(), show);
    if let Some(input) = early.filter(|_| session.is_open) {
        session.send(calls, input, show);
    }
    while session.is_open {
        session.step(calls, inputs, show);
    }
    if session.has_to_reload {
        calls.reload();
    }
}

#[derive(Default)]
struct Session {
    id: String,
    is_open: bool,
    last: SettingsUiUpdate,
    has_shown: bool,
    looks_without_window: u32,
    /// Whether the viewer did anything in the plugin's windows. Some plugins keep notes of their
    /// own when their settings are merely opened, which is no reason to load them anew.
    is_used: bool,
    has_to_reload: bool,
}

impl Session {
    fn step(
        &mut self,
        calls: &dyn SettingsUiCalls,
        inputs: &Receiver<SettingsUiInput>,
        show: &dyn Fn(Answer),
    ) {
        match inputs.recv_timeout(self.pause()) {
            Ok(first) => {
                for input in without_passed_moves(first, inputs.try_iter()) {
                    if self.is_open {
                        self.send(calls, input, show);
                    }
                }
            }
            Err(RecvTimeoutError::Timeout) => self.take(calls.poll(&self.id), show),
            Err(RecvTimeoutError::Disconnected) => {
                // Nobody looks any more; what it still says is not shown.
                self.take(calls.close(&self.id), &|_| ());
                self.is_open = false;
            }
        }
    }

    fn pause(&self) -> Duration {
        if self.last.mode == SettingsUiMode::Waiting {
            WAITING
        } else if self.last.has_more_frames {
            MOVING
        } else {
            RESTING
        }
    }

    fn send(&mut self, calls: &dyn SettingsUiCalls, input: SettingsUiInput, show: &dyn Fn(Answer)) {
        self.is_used |= is_use(&input);
        self.take(calls.input(&self.id, &input), show);
    }

    fn take(&mut self, answer: Answer, show: &dyn Fn(Answer)) {
        let update = match answer {
            Ok(update) => update,
            Err(error) => {
                self.is_open = false;
                return show(Err(error));
            }
        };
        self.is_open = update.open;
        self.has_to_reload |= update.restart || (update.dirty && self.is_used);
        if !update.session_id.is_empty() {
            self.id.clone_from(&update.session_id);
        }
        if self.is_news(&update) {
            show(Ok(update.clone()));
        }
        self.last = SettingsUiUpdate {
            frame: None,
            ..update
        };
    }

    fn is_news(&mut self, update: &SettingsUiUpdate) -> bool {
        if update.mode == SettingsUiMode::Waiting && self.has_shown {
            self.looks_without_window += 1;
            return self.looks_without_window == LOOKS_BEFORE_HIDING;
        }
        self.has_shown |= matches!(update.mode, SettingsUiMode::Compose | SettingsUiMode::Views);
        self.looks_without_window = 0;
        !update.open
            || update.frame.is_some()
            || update.toast.is_some()
            || update.external_url.is_some()
            || update.copied.is_some()
            || update.wants_clipboard
            || update.screen != self.last.screen
            || update.mode != self.last.mode
    }
}

fn is_use(input: &SettingsUiInput) -> bool {
    !matches!(
        input,
        SettingsUiInput::PointerMove { .. } | SettingsUiInput::Resize(_) | SettingsUiInput::Back
    )
}

/// `first` and what waits behind it, in order. Of moves and of sizes that directly follow each
/// other only the last one counts, so a slow plugin does not fall behind the mouse.
fn without_passed_moves(
    first: SettingsUiInput,
    waiting: impl Iterator<Item = SettingsUiInput>,
) -> Vec<SettingsUiInput> {
    let mut kept = vec![first];
    for input in waiting {
        let is_passed = matches!(
            (kept.last(), &input),
            (
                Some(SettingsUiInput::PointerMove { .. }),
                SettingsUiInput::PointerMove { .. }
            ) | (Some(SettingsUiInput::Resize(_)), SettingsUiInput::Resize(_))
        );
        if is_passed {
            kept.pop();
        }
        kept.push(input);
    }
    kept
}

#[cfg(test)]
#[path = "settings_ui_worker_tests.rs"]
mod tests;
