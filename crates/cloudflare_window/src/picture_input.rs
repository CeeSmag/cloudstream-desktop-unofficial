//! Does in a page what the viewer did in its picture (Linux): each action becomes the event GTK would have
//! made of it. The page's browser sees no difference to a window on the screen; nothing goes through the
//! page itself.

use std::cell::Cell;

use cloudflare_bridge::{PageAction, PageKey, PagePoint};
use gtk::gdk::keys::{constants as names, Key};
use gtk::gdk::{self, ffi, EventType, ModifierType};
use gtk::glib::{self, translate::ToGlibPtr};
use gtk::prelude::*;

/// What the app scrolls for one notch of a wheel, at 100 %.
const NOTCH: f64 = 60.0;
/// The main mouse button's number.
const MAIN_BUTTON: u32 = 1;

/// What the viewer holds down in the page.
#[derive(Default)]
pub(crate) struct PageHands {
    holds_button: Cell<bool>,
}

impl PageHands {
    /// Hands `action` to the page in `view`. `pixel` pixels of the picture are one of GTK's units, and
    /// the page is zoomed by `zoom`.
    pub(crate) fn act(&self, view: &gtk::Widget, action: PageAction, (pixel, zoom): (f64, f64)) {
        let at = |point: PagePoint| (f64::from(point.x) / pixel, f64::from(point.y) / pixel);
        match action {
            PageAction::Move(point) => self.point(view, at(point)),
            PageAction::Leave => self.leave(view),
            PageAction::Press(point) => {
                // As the system would have it: the pointer is there before it presses.
                self.point(view, at(point));
                take_keyboard(view);
                self.click(view, EventType::ButtonPress, at(point));
                self.holds_button.set(true);
            }
            PageAction::Release(point) => {
                self.click(view, EventType::ButtonRelease, at(point));
                self.holds_button.set(false);
            }
            PageAction::Wheel {
                at: point,
                right,
                down,
            } => {
                let notches = |far: i32| f64::from(far) / (NOTCH * zoom * pixel);
                scroll(view, at(point), (notches(right), notches(down)));
            }
            PageAction::Key {
                key,
                with_shift,
                is_down,
            } => press_key(view, key, with_shift, is_down),
        }
    }

    /// The page is not before the viewer any more, so they hold nothing in it.
    pub(crate) fn let_go(&self) {
        self.holds_button.set(false);
    }

    fn held(&self) -> ffi::GdkModifierType {
        if self.holds_button.get() {
            ModifierType::BUTTON1_MASK.bits()
        } else {
            0
        }
    }

    fn point(&self, view: &gtk::Widget, (x, y): (f64, f64)) {
        let mut event = gdk::Event::new(EventType::MotionNotify);
        if let Some(motion) = event.downcast_mut::<gdk::EventMotion>() {
            let fields = motion.as_mut();
            fields.window = window_of(view);
            fields.time = now();
            (fields.x, fields.y) = (x, y);
            (fields.x_root, fields.y_root) = (x, y);
            fields.state = self.held();
        }
        send(view, event, pointer(view));
    }

    fn leave(&self, view: &gtk::Widget) {
        let mut event = gdk::Event::new(EventType::LeaveNotify);
        if let Some(crossing) = event.downcast_mut::<gdk::EventCrossing>() {
            let fields = crossing.as_mut();
            fields.window = window_of(view);
            fields.time = now();
            (fields.x, fields.y) = (-1.0, -1.0);
            fields.state = self.held();
        }
        send(view, event, pointer(view));
    }

    fn click(&self, view: &gtk::Widget, kind: EventType, (x, y): (f64, f64)) {
        let mut event = gdk::Event::new(kind);
        if let Some(button) = event.downcast_mut::<gdk::EventButton>() {
            let fields = button.as_mut();
            fields.window = window_of(view);
            fields.time = now();
            (fields.x, fields.y) = (x, y);
            (fields.x_root, fields.y_root) = (x, y);
            fields.button = MAIN_BUTTON;
            fields.state = self.held();
        }
        send(view, event, pointer(view));
    }
}

fn scroll(view: &gtk::Widget, (x, y): (f64, f64), (right, down): (f64, f64)) {
    let mut event = gdk::Event::new(EventType::Scroll);
    if let Some(wheel) = event.downcast_mut::<gdk::EventScroll>() {
        let fields = wheel.as_mut();
        fields.window = window_of(view);
        fields.time = now();
        (fields.x, fields.y) = (x, y);
        (fields.x_root, fields.y_root) = (x, y);
        fields.direction = ffi::GDK_SCROLL_SMOOTH;
        (fields.delta_x, fields.delta_y) = (right, down);
    }
    send(view, event, pointer(view));
}

fn press_key(view: &gtk::Widget, key: PageKey, with_shift: bool, is_down: bool) {
    let value = key_value(key);
    let mut event = gdk::Event::new(if is_down {
        EventType::KeyPress
    } else {
        EventType::KeyRelease
    });
    if let Some(pressed) = event.downcast_mut::<gdk::EventKey>() {
        let fields = pressed.as_mut();
        fields.window = window_of(view);
        fields.time = now();
        fields.keyval = value;
        fields.hardware_keycode = place_on_keyboard(view, value);
        if with_shift {
            fields.state = ModifierType::SHIFT_MASK.bits();
        }
    }
    let keyboard = seat(view).and_then(|seat| seat.keyboard());
    send(view, event, keyboard);
}

fn key_value(key: PageKey) -> u32 {
    *match key {
        PageKey::Tab => names::Tab,
        PageKey::Enter => names::Return,
        PageKey::Backspace => names::BackSpace,
        PageKey::Delete => names::Delete,
        PageKey::Left => names::Left,
        PageKey::Right => names::Right,
        PageKey::Up => names::Up,
        PageKey::Down => names::Down,
        PageKey::Home => names::Home,
        PageKey::End => names::End,
        PageKey::PageUp => names::Page_Up,
        PageKey::PageDown => names::Page_Down,
        PageKey::Text(letter) => Key::from_unicode(letter),
    }
}

/// The number of the key that types `value` on the viewer's keyboard; 0 when there is none.
fn place_on_keyboard(view: &gtk::Widget, value: u32) -> u16 {
    let keys = gdk::Keymap::for_display(&view.display())
        .map(|keymap| keymap.entries_for_keyval(value))
        .unwrap_or_default();
    keys.first()
        .and_then(|key| u16::try_from(key.keycode()).ok())
        .unwrap_or(0)
}

/// Typing goes to the page from now on.
fn take_keyboard(view: &gtk::Widget) {
    view.grab_focus();
    let window = view
        .toplevel()
        .and_then(|top| top.downcast::<gtk::Window>().ok());
    // GTK's X11 half ends the program when it is told that a window it has not shown is in front. Keys
    // reach the page there without it.
    let is_wayland = view.display().type_().name() == "GdkWaylandDisplay";
    let Some(window) = window.filter(|window| is_wayland && !window.is_active()) else {
        return;
    };
    let mut event = gdk::Event::new(EventType::FocusChange);
    if let Some(focus) = event.downcast_mut::<gdk::EventFocus>() {
        let fields = focus.as_mut();
        fields.window = window_of(window.upcast_ref());
        fields.in_ = 1;
    }
    window.event(&event);
}

fn send(view: &gtk::Widget, mut event: gdk::Event, device: Option<gdk::Device>) {
    event.set_device(device.as_ref());
    view.event(&event);
}

fn seat(view: &gtk::Widget) -> Option<gdk::Seat> {
    view.display().default_seat()
}

fn pointer(view: &gtk::Widget) -> Option<gdk::Device> {
    seat(view).and_then(|seat| seat.pointer())
}

/// The view's window for an event, which lets go of it when it goes.
fn window_of(view: &gtk::Widget) -> *mut ffi::GdkWindow {
    view.window().to_glib_full()
}

/// GTK's clock: milliseconds that start over after 49 days.
fn now() -> u32 {
    let milliseconds = glib::monotonic_time() / 1_000;
    u32::try_from(milliseconds & i64::from(u32::MAX)).unwrap_or(0)
}
