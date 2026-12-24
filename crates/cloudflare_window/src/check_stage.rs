//! A check's window and whether the viewer sees it. The app's card shows a check only when the
//! viewer has something to do on it; until then its window is open out of sight, so that the
//! browser runs the page at full speed.

use std::rc::Rc;

use cloudflare_bridge::CardPlacement;
use tao::window::Window;

use crate::window_place::WindowPlace;

pub(crate) struct CheckStage {
    pub(crate) window: Rc<Window>,
    /// The app's card the window belongs to; None for an ordinary window, which cannot run its
    /// page out of sight.
    card: Option<CardPlacement>,
    place: WindowPlace,
    /// The viewer is to see the window.
    is_wanted: bool,
    /// The viewer sees the window.
    is_shown: bool,
    /// The window is open, be it out of sight.
    is_open: bool,
    /// The window takes the keyboard when it is shown.
    takes_keyboard: bool,
}

impl CheckStage {
    pub(crate) fn new(window: Rc<Window>, card: Option<CardPlacement>, is_wanted: bool) -> Self {
        Self {
            window,
            card: card.filter(|card| cfg!(windows) && card.is_attached()),
            place: WindowPlace::default(),
            is_wanted,
            is_shown: false,
            is_open: false,
            takes_keyboard: false,
        }
    }

    /// True when the window belongs to the app's card and can run its page out of sight.
    pub(crate) fn is_attached(&self) -> bool {
        self.card.is_some()
    }

    pub(crate) fn is_shown(&self) -> bool {
        self.is_shown
    }

    /// True when a page may run in the window now.
    pub(crate) fn may_run(&self) -> bool {
        self.is_wanted || self.is_attached()
    }

    /// The viewer is to see the window as soon as it has a page.
    pub(crate) fn want(&mut self, takes_keyboard: bool) {
        self.is_wanted = true;
        self.takes_keyboard |= takes_keyboard;
    }

    /// Opens the window for a page that is loaded: before the viewer's eyes when it is wanted
    /// there, else out of sight.
    pub(crate) fn open(&mut self) {
        if self.is_attached() {
            self.put_in_place();
        } else {
            self.is_shown = true;
        }
        if !std::mem::replace(&mut self.is_open, true) {
            #[cfg(windows)]
            crate::windows_presentation::show(&self.window);
            #[cfg(not(windows))]
            self.window.set_visible(true);
        }
        if self.is_shown && std::mem::take(&mut self.takes_keyboard) {
            #[cfg(windows)]
            crate::windows_presentation::activate(&self.window);
            #[cfg(not(windows))]
            self.window.set_focus();
        }
    }

    /// Keeps the window where the app wants its card. An ordinary window stays where the viewer
    /// put it.
    pub(crate) fn follow(&mut self, card: &CardPlacement) {
        if let Some(known) = self.card.as_mut() {
            *known = *card;
            if self.is_open {
                self.put_in_place();
            }
        }
    }

    /// The viewer no longer has to see the window. False when it closed, because its page cannot
    /// run out of sight.
    pub(crate) fn leave_card(&mut self) -> bool {
        self.is_wanted = false;
        self.takes_keyboard = false;
        if self.is_attached() {
            self.is_shown = false;
            self.put_in_place();
            return true;
        }
        let was_shown = self.is_shown;
        self.close();
        !was_shown
    }

    pub(crate) fn close(&mut self) {
        self.is_wanted = false;
        self.takes_keyboard = false;
        self.is_shown = false;
        self.is_open = false;
        #[cfg(windows)]
        crate::windows_presentation::hide(&self.window);
        #[cfg(not(windows))]
        self.window.set_visible(false);
    }

    fn put_in_place(&mut self) {
        let Some(card) = self.card else {
            return;
        };
        if self.is_wanted {
            // While the app is minimised its windows are hidden with it, wherever they are.
            self.is_shown |= self.place.put_on_card(&self.window, &card);
        }
        if !self.is_shown {
            self.place.put_out_of_sight(&self.window, &card);
        }
    }
}
