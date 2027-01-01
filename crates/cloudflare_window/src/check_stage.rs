//! A check's window and whether the viewer sees it. It opens on the app's card for a page they have to
//! answer, and outside every screen for one that may go on without them.

use std::rc::Rc;
use std::time::{Duration, Instant};

use cloudflare_bridge::CardPlacement;

use crate::check_window::CheckWindow;
use crate::window_place::WindowPlace;

/// How long after a move the next one is expected.
const STILL_MOVING: Duration = Duration::from_millis(300);

pub(crate) struct CheckStage {
    pub(crate) window: Rc<CheckWindow>,
    /// The app's card the window belongs to; None for an ordinary window.
    card: Option<CardPlacement>,
    place: WindowPlace,
    /// The viewer is to see the window.
    is_wanted: bool,
    /// The check has the card, or an ordinary window that is open.
    is_shown: bool,
    /// The window is open, be it out of sight. On the card it is closed while its next page is on its
    /// way.
    is_open: bool,
    /// The window takes the keyboard when it is shown.
    takes_keyboard: bool,
    /// When the card last moved, with the app's window or to it.
    moved_at: Option<Instant>,
}

impl CheckStage {
    pub(crate) fn new(
        window: Rc<CheckWindow>,
        card: Option<CardPlacement>,
        is_wanted: bool,
    ) -> Self {
        Self {
            window,
            card: card.filter(WindowPlace::is_part_of_app),
            place: WindowPlace::default(),
            is_wanted,
            is_shown: false,
            is_open: false,
            takes_keyboard: false,
            moved_at: None,
        }
    }

    /// True while the app's window is being moved or resized, as far as one can tell.
    pub(crate) fn is_moving(&self, now: Instant) -> bool {
        self.moved_at
            .is_some_and(|moved| now.saturating_duration_since(moved) < STILL_MOVING)
    }

    /// True when the window belongs to the app's card.
    pub(crate) fn is_attached(&self) -> bool {
        self.card.is_some()
    }

    pub(crate) fn is_shown(&self) -> bool {
        self.is_shown
    }

    /// True when a page in the window is before the viewer's eyes, or will be once it is there: the
    /// check has its place, and the app is not minimised.
    pub(crate) fn is_in_view(&self) -> bool {
        self.is_wanted && self.card.is_none_or(|card| WindowPlace::has_room(&card))
    }

    /// The viewer is to see the window as soon as it has a page.
    pub(crate) fn want(&mut self, takes_keyboard: bool) {
        self.is_wanted = true;
        self.takes_keyboard |= takes_keyboard;
    }

    /// Opens the window before the viewer's eyes for a page that is there or about to start.
    pub(crate) fn open(&mut self) {
        self.put_in_place();
        self.is_shown |= !self.is_attached();
        self.unhide();
        if self.is_shown && std::mem::take(&mut self.takes_keyboard) {
            #[cfg(windows)]
            crate::windows_presentation::activate(&self.window);
            #[cfg(not(windows))]
            self.window.set_focus();
        }
    }

    fn unhide(&mut self) {
        if !std::mem::replace(&mut self.is_open, true) {
            #[cfg(windows)]
            crate::windows_presentation::show(&self.window);
            #[cfg(not(windows))]
            self.window.set_visible(true);
        }
    }

    /// Keeps the card for a page that is on its way, or whose answer is. The window itself closes
    /// meanwhile: without a page it is a black hole in the card, which has something to say.
    pub(crate) fn await_page(&mut self) {
        if self.is_attached() {
            self.hide();
        }
    }

    /// Keeps the window where the app wants its card. An ordinary window stays where the viewer
    /// put it.
    pub(crate) fn follow(&mut self, card: &CardPlacement) {
        if let Some(known) = self.card.as_mut() {
            *known = *card;
            if self.is_shown {
                self.put_in_place();
            }
        }
    }

    /// The viewer no longer has to see the window.
    pub(crate) fn close(&mut self) {
        self.is_wanted = false;
        self.takes_keyboard = false;
        self.is_shown = false;
        self.hide();
    }

    fn hide(&mut self) {
        self.is_open = false;
        #[cfg(windows)]
        crate::windows_presentation::hide(&self.window);
        #[cfg(not(windows))]
        self.window.set_visible(false);
    }

    fn put_in_place(&mut self) {
        let Some(card) = self.card.filter(|_| self.is_wanted) else {
            return;
        };
        // While the app is minimised its windows are hidden with it, wherever they are.
        let moved = self.place.put_on_card(&self.window, &card);
        self.is_shown |= moved.is_some();
        if moved == Some(true) {
            self.moved_at = Some(Instant::now());
        }
    }

    /// Opens the window where no screen is: only in an open window the browser runs a page at full
    /// speed.
    pub(crate) fn open_out_of_sight(&mut self) {
        if let Some(card) = self.card {
            self.place.put_out_of_sight(&self.window, &card);
            self.unhide();
        }
    }
}
