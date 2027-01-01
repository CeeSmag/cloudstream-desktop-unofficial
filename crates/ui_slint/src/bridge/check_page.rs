//! Draws a site's page on the check card and hands the viewer's mouse and keys to it, where the page
//! cannot be a window on the app's (Linux).

use cloudflare_bridge::{PageAction, PageInput, PagePicture, PagePoint};
use slint::{ComponentHandle, Image, Rgb8Pixel, SharedPixelBuffer};

use crate::check_page_input::{page_key, pixel_at};
use crate::{CheckCardState, CheckPointer, CloudStream};

use super::bridge_context::BridgeContext;

/// The page the viewer sees on the card.
#[derive(Debug, Default)]
pub(crate) struct DrawnPage {
    /// The last news of it the UI has seen.
    serial: u64,
    shown: Option<ShownPage>,
    /// The page the main button went down in. Its release belongs to that page, and to no other that
    /// took its place.
    pressed: Option<u64>,
    /// Where the pointer was last, so a pointer that rests says nothing.
    pointer: Option<PagePoint>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct ShownPage {
    number: u64,
    size: (u32, u32),
}

impl DrawnPage {
    fn show(&mut self, picture: Option<&PagePicture>) {
        let shown = picture.map(|picture| ShownPage {
            number: picture.page,
            size: (picture.width, picture.height),
        });
        if shown != self.shown {
            self.pointer = None;
        }
        self.shown = shown;
    }

    /// What the page hears of the pointer at `spot`.
    fn point(&mut self, kind: CheckPointer, spot: (f32, f32)) -> Option<PageInput> {
        let ShownPage { number, size } = self.shown?;
        let at = pixel_at(spot, size);
        let (page, action) = match kind {
            CheckPointer::Move if self.pointer == Some(at) => return None,
            CheckPointer::Move => (number, PageAction::Move(at)),
            CheckPointer::Press => {
                self.pressed = Some(number);
                (number, PageAction::Press(at))
            }
            CheckPointer::Release => (self.pressed.take()?, PageAction::Release(at)),
            CheckPointer::Leave => (number, PageAction::Leave),
        };
        self.pointer = (kind != CheckPointer::Leave).then_some(at);
        Some(PageInput { page, action })
    }
}

pub(crate) fn wire_check_page(ctx: &BridgeContext, ui: &CloudStream) {
    let card = ui.global::<CheckCardState>();
    let c = ctx.clone();
    card.on_pointer(move |kind, x, y| {
        let input = with_page(&c, |page| page.point(kind, (x, y)));
        send(&c, input);
    });
    let c = ctx.clone();
    card.on_wheel(move |x, y, right, down| {
        let scale = c.window().map_or(1.0, |ui| ui.window().scale_factor());
        let input = with_page(&c, |page| {
            let ShownPage { number, size } = page.shown?;
            Some(PageInput {
                page: number,
                action: PageAction::Wheel {
                    at: pixel_at((x, y), size),
                    right: to_pixels(right * scale),
                    down: to_pixels(down * scale),
                },
            })
        });
        send(&c, input);
    });
    let c = ctx.clone();
    card.on_key(move |text, with_shift, is_down| {
        let input = with_page(&c, |page| {
            Some(PageInput {
                page: page.shown?.number,
                action: PageAction::Key {
                    key: page_key(&text)?,
                    with_shift,
                    is_down,
                },
            })
        });
        send(&c, input);
    });
    let c = ctx.clone();
    card.on_give_keyboard_back(move || {
        if let Some(ui) = c.window() {
            give_keyboard_back(&ui);
        }
    });
}

fn with_page<T>(ctx: &BridgeContext, act: impl FnOnce(&mut DrawnPage) -> T) -> T {
    act(&mut ctx.session.borrow_mut().check_card.page)
}

fn send(ctx: &BridgeContext, input: Option<PageInput>) {
    let extras = ctx.extras.borrow();
    if let (Some(input), Some(watch)) = (input, extras.cloudflare.as_ref()) {
        watch.page_input(input);
    }
}

#[allow(clippy::cast_possible_truncation)] // a wheel turns by a few hundred pixels
fn to_pixels(length: f32) -> i32 {
    length.round() as i32
}

/// Draws what changed in the page since the last time.
pub(crate) fn draw_check_page(ctx: &BridgeContext, ui: &CloudStream) {
    let seen = ctx.session.borrow().check_card.page.serial;
    let news = {
        let extras = ctx.extras.borrow();
        let watch = extras.cloudflare.as_ref();
        watch.and_then(|watch| watch.picture().newer_than(seen))
    };
    if let Some(news) = news {
        with_page(ctx, |page| page.serial = news.serial);
        show_page(ctx, ui, news.picture.as_ref());
    }
}

fn show_page(ctx: &BridgeContext, ui: &CloudStream, picture: Option<&PagePicture>) {
    with_page(ctx, |page| page.show(picture));
    let card = ui.global::<CheckCardState>();
    card.set_page(picture.map(to_image).unwrap_or_default());
    card.set_page_shown(picture.is_some());
    // Without its page nothing on the card has the keyboard, and the app would hear no key at all.
    if picture.is_none() && card.get_page_has_keyboard() {
        give_keyboard_back(ui);
    }
}

/// A copy: the picture's own pixels are patched with the next change.
fn to_image(picture: &PagePicture) -> Image {
    Image::from_rgb8(SharedPixelBuffer::<Rgb8Pixel>::clone_from_slice(
        &picture.rgb,
        picture.width,
        picture.height,
    ))
}

fn give_keyboard_back(ui: &CloudStream) {
    let card = ui.global::<CheckCardState>();
    card.set_page_has_keyboard(false);
    if ui.get_player_open() {
        card.set_keyboard_back(card.get_keyboard_back().wrapping_add(1));
    } else {
        ui.invoke_focus_main();
    }
}

#[cfg(test)]
#[path = "check_page_tests.rs"]
mod tests;
