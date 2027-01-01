//! A window that is on no screen and whose picture the app draws in its card (Linux).
//!
//! Wayland lets no program place its windows, so a check's page cannot lie over the app's card as it does
//! on Windows. Here the page is in a window GTK keeps in memory. The browser takes it for one that is
//! seen and runs the page at full speed; while the check is on the card, each part of the page that
//! changes goes to the app. A page at rest costs nothing.

use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use cloudflare_bridge::{
    CardHost, CardPlacement, PageInput, PictureHeader, PicturePart, FULL_SCALE,
};
use gtk::cairo;
use gtk::glib;
use gtk::prelude::*;
use webkit2gtk::{WebView, WebViewExt};

use crate::outbox::send_picture;
use crate::picture_input::PageHands;
use crate::picture_pixels::{joined, part_of, rgb_of};

/// The shortest time between two pictures. A check's page has a small wheel that turns; more pictures a
/// second would not make it look better.
const PICTURE_TIME: Duration = Duration::from_millis(33);
/// The font resolution at which a page has the size its zoom says: 96 dots per inch, in the unit of
/// GTK's setting. WebKit multiplies the desktop's own one in, which the app's scale has already.
const PLAIN_FONT_DPI: i32 = 96 * 1024;

/// The number of the next picture's page, over all checks: a click names the page it was meant for.
static NEXT_PAGE: AtomicU64 = AtomicU64::new(1);

/// Size in the app's pixels, and how large the app draws everything.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Shape {
    width: u32,
    height: u32,
    scale: u32,
}

pub(crate) struct PictureWindow {
    screen: Rc<Screen>,
}

struct Screen {
    window: gtk::OffscreenWindow,
    container: gtk::Box,
    shape: Cell<Shape>,
    hands: PageHands,
    sending: RefCell<Sending>,
}

/// What the app knows of the picture.
#[derive(Default)]
struct Sending {
    is_open: bool,
    is_on_card: bool,
    /// The page the app shows; None while it shows none.
    page: Option<u64>,
    /// What changed since the last picture.
    changed: Option<PicturePart>,
    last: Option<Instant>,
    is_due: bool,
}

impl Shape {
    fn of(card: &CardPlacement) -> Option<Self> {
        let CardHost::Picture { scale } = card.host else {
            return None;
        };
        Some(Self {
            width: card.width,
            height: card.height,
            scale,
        })
    }

    fn whole(self) -> PicturePart {
        PicturePart {
            left: 0,
            top: 0,
            width: self.width,
            height: self.height,
        }
    }

    fn zoom(self) -> f64 {
        f64::from(self.scale) / f64::from(FULL_SCALE)
    }
}

impl PictureWindow {
    /// None when the app does not draw the page itself.
    pub(crate) fn for_card(card: &CardPlacement) -> Option<Self> {
        let shape = Shape::of(card)?;
        if let Some(settings) = gtk::Settings::default() {
            settings.set_gtk_xft_dpi(PLAIN_FONT_DPI);
        }
        let window = gtk::OffscreenWindow::new();
        let container = gtk::Box::new(gtk::Orientation::Vertical, 0);
        window.add(&container);
        container.show();
        // GTK tells the screen's scale of a window it has not made yet, which is not this window's own.
        window.realize();
        let screen = Rc::new(Screen {
            window,
            container,
            shape: Cell::new(shape),
            hands: PageHands::default(),
            sending: RefCell::default(),
        });
        screen.fit_window();
        let weak = Rc::downgrade(&screen);
        screen.window.connect_damage_event(move |_, event| {
            if let Some(screen) = weak.upgrade() {
                screen.was_drawn(event.area());
            }
            false
        });
        Some(Self { screen })
    }

    /// Draws a page that is new in the window as large as the app draws everything.
    pub(crate) fn fit_page(&self, view: &WebView) {
        view.set_zoom_level(self.screen.zoom());
    }

    pub(crate) fn container(&self) -> gtk::Box {
        self.screen.container.clone()
    }

    /// Width and height in the app's pixels.
    pub(crate) fn size(&self) -> (u32, u32) {
        let shape = self.screen.shape.get();
        (shape.width, shape.height)
    }

    /// The page runs while the window is open, seen or not.
    pub(crate) fn set_open(&self, is_open: bool) {
        self.screen.window.set_visible(is_open);
        self.screen.change(|sending| sending.is_open = is_open);
    }

    /// The card shows this window from now on, in this size.
    pub(crate) fn put_on_card(&self, card: &CardPlacement) {
        self.screen.take_shape(card);
        self.screen.change(|sending| sending.is_on_card = true);
    }

    /// The page runs on without being seen, in the size it will have on the card.
    pub(crate) fn put_out_of_sight(&self, card: &CardPlacement) {
        self.screen.take_shape(card);
        self.screen.change(|sending| sending.is_on_card = false);
    }

    /// Does in the page what the viewer did in its picture; false when they saw another page.
    pub(crate) fn take_input(&self, input: &PageInput) -> bool {
        let screen = &self.screen;
        if screen.sending.borrow().page != Some(input.page) {
            return false;
        }
        let views = screen.container.children();
        if let Some(view) = views.iter().find(|view| view.is::<WebView>()) {
            let pixel = f64::from(screen.window.scale_factor());
            screen.hands.act(view, input.action, (pixel, screen.zoom()));
        }
        true
    }
}

impl Drop for PictureWindow {
    fn drop(&mut self) {
        self.set_open(false);
        // GTK keeps its windows until they are told to go.
        self.screen.window.close();
    }
}

impl Screen {
    /// The page's zoom. GTK may draw everything larger by a whole number by itself.
    fn zoom(&self) -> f64 {
        self.shape.get().zoom() / f64::from(self.window.scale_factor())
    }

    fn take_shape(&self, card: &CardPlacement) {
        let Some(shape) = Shape::of(card) else { return };
        if self.shape.replace(shape) == shape {
            return;
        }
        self.fit_window();
        for view in self.container.children() {
            if let Some(view) = view.downcast_ref::<WebView>() {
                view.set_zoom_level(self.zoom());
            }
        }
        // The page is drawn anew for it, which brings the picture along.
        self.sending.borrow_mut().changed = Some(shape.whole());
    }

    fn fit_window(&self) {
        let pixel = u32::try_from(self.window.scale_factor())
            .unwrap_or(1)
            .max(1);
        let side = |length: u32| i32::try_from(length.div_ceil(pixel)).unwrap_or(i32::MAX);
        let shape = self.shape.get();
        self.window
            .set_default_size(side(shape.width), side(shape.height));
    }

    /// Changes what the app may see. A page that comes before the viewer's eyes gets a number of its own.
    fn change(self: &Rc<Self>, act: impl FnOnce(&mut Sending)) {
        let mut sending = self.sending.borrow_mut();
        let was_open = sending.is_open;
        act(&mut sending);
        let is_seen = sending.is_open && sending.is_on_card;
        if is_seen == sending.page.is_some() {
            return;
        }
        if is_seen {
            sending.page = Some(NEXT_PAGE.fetch_add(1, Ordering::Relaxed));
            sending.changed = Some(self.shape.get().whole());
        } else {
            sending.page = None;
        }
        drop(sending);
        if !is_seen {
            self.hands.let_go();
            send_picture(None);
        } else if was_open {
            self.send_soon();
        } // else the window is about to be drawn for the first time
    }

    /// GTK has drawn `area` of the window anew.
    fn was_drawn(self: &Rc<Self>, area: gtk::gdk::Rectangle) {
        let size = (self.shape.get().width, self.shape.get().height);
        let area = (area.x(), area.y(), area.width(), area.height());
        let Some(part) = part_of(area, self.window.scale_factor(), size) else {
            return;
        };
        {
            let mut sending = self.sending.borrow_mut();
            if sending.page.is_none() {
                return;
            }
            sending.changed = Some(match sending.changed {
                Some(before) => joined(before, part),
                None => part,
            });
        }
        self.send_soon();
    }

    fn send_soon(self: &Rc<Self>) {
        let mut sending = self.sending.borrow_mut();
        if std::mem::replace(&mut sending.is_due, true) {
            return;
        }
        let since = sending.last.map_or(PICTURE_TIME, |last| last.elapsed());
        let screen: Weak<Self> = Rc::downgrade(self);
        glib::timeout_add_local_once(PICTURE_TIME.saturating_sub(since), move || {
            if let Some(screen) = screen.upgrade() {
                screen.send();
            }
        });
    }

    fn send(&self) {
        let (page, part) = {
            let mut sending = self.sending.borrow_mut();
            sending.is_due = false;
            sending.last = Some(Instant::now());
            (sending.page, sending.changed.take())
        };
        let (Some(page), Some(part)) = (page, part) else {
            return;
        };
        let shape = self.shape.get();
        let Some(header) = PictureHeader::new(page, (shape.width, shape.height), part) else {
            tracing::warn!(
                ?shape,
                "the check's page is too large to be shown on the card"
            );
            return;
        };
        match self.copy(part) {
            Ok(pixels) => send_picture(Some((&header, &pixels))),
            Err(error) => tracing::warn!(%error, "could not copy the check's page"),
        }
    }

    /// The pixels of `part` as the browser drew them.
    fn copy(&self, part: PicturePart) -> Result<Vec<u8>, String> {
        let text = |error: cairo::Error| error.to_string();
        let drawn = self.window.surface().ok_or("nothing is drawn yet")?;
        let side = |length: u32| i32::try_from(length).map_err(|error| error.to_string());
        let (width, height) = (side(part.width)?, side(part.height)?);
        let image =
            cairo::ImageSurface::create(cairo::Format::Rgb24, width, height).map_err(text)?;
        let pixel = f64::from(self.window.scale_factor());
        image.set_device_scale(pixel, pixel);
        let painter = cairo::Context::new(&image).map_err(text)?;
        let (left, top) = (f64::from(part.left) / pixel, f64::from(part.top) / pixel);
        painter
            .set_source_surface(&drawn, -left, -top)
            .map_err(text)?;
        painter.paint().map_err(text)?;
        drop(painter);
        let row = usize::try_from(image.stride()).map_err(|error| error.to_string())?;
        let mut pixels = Vec::new();
        image
            .with_data(|data| pixels = rgb_of(data, row, part.width))
            .map_err(|error| error.to_string())?;
        Ok(pixels)
    }
}
