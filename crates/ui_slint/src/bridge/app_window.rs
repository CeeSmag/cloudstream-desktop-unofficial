//! The app window's handle in the system, and how a site's check becomes part of it.

use cloudflare_bridge::{CardHost, FULL_SCALE};
use slint::ComponentHandle;

use crate::CloudStream;

/// The handle other programs and the system's composer attach things to. 0 where windows cannot be
/// attached to another program's (Linux), `None` while there is no window yet.
#[cfg(windows)]
pub(crate) fn app_window(ui: &CloudStream) -> Option<isize> {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    let window = ui.window().window_handle();
    match window.window_handle().ok()?.as_raw() {
        RawWindowHandle::Win32(handle) => Some(handle.hwnd.get()),
        _ => None,
    }
}

#[cfg(not(windows))]
pub(crate) fn app_window(ui: &CloudStream) -> Option<isize> {
    let _ = ui.window();
    Some(0)
}

/// Who shows the page on the check card. `None` while there is no window yet.
pub(crate) fn card_host(ui: &CloudStream, own_window: bool) -> Option<CardHost> {
    if own_window {
        return Some(CardHost::OwnWindow);
    }
    if cfg!(target_os = "linux") {
        // Wayland lets no program place its window on another one's.
        let scale = card_scale(ui.window().scale_factor());
        return Some(CardHost::Picture { scale });
    }
    app_window(ui).map(|handle| match handle {
        0 => CardHost::OwnWindow,
        handle => CardHost::AppWindow(handle),
    })
}

#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // bounded just before the cast
fn card_scale(factor: f32) -> u32 {
    let whole = f64::from(FULL_SCALE);
    (f64::from(factor) * whole)
        .round()
        .clamp(whole / 4.0, whole * 10.0) as u32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_page_is_drawn_as_large_as_the_app() {
        let scales = [1.0, 1.25, 1.5, 0.0, 99.0].map(card_scale);
        assert_eq!(scales, [1_000, 1_250, 1_500, 250, 10_000]);
    }
}
