//! The app window's handle in the system.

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
