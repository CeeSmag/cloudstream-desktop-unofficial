//! Windows presentation under the foreground permission granted by CloudStream.
use tao::{platform::windows::WindowExtWindows, window::Window};
use winsafe::{co, prelude::*, HWND, RECT};

#[allow(unsafe_code)]
fn with_handle(window: &Window, operation: impl FnOnce(&HWND)) {
    // SAFETY: Tao owns this live HWND on the event-loop thread throughout this call.
    // The wrapper neither destroys it nor escapes this function.
    let handle = unsafe { HWND::from_ptr(window.hwnd() as *mut _) };
    operation(&handle);
}

/// The screen position of the bottom right corner of the app's window, without its frame. None when
/// the window is gone or minimised.
pub(super) fn client_corner(owner: isize) -> Option<(i32, i32)> {
    client_area(owner).map(|area| (area.right, area.bottom))
}

/// The same for its top left corner.
pub(super) fn client_origin(owner: isize) -> Option<(i32, i32)> {
    client_area(owner).map(|area| (area.left, area.top))
}

#[allow(unsafe_code)]
fn client_area(owner: isize) -> Option<RECT> {
    // SAFETY: The handle is only asked about its state. Windows checks every handle it is given,
    // so a closed window makes these calls fail; the wrapper never destroys it.
    let handle = unsafe { HWND::from_ptr(owner as *mut _) };
    if !handle.IsWindow() || handle.IsIconic() {
        return None;
    }
    let mut area = handle.GetClientRect().ok()?;
    handle.ClientToScreenRc(&mut area).ok()?;
    Some(area)
}

pub(super) fn show(window: &Window) {
    with_handle(window, |handle| {
        handle.ShowWindow(co::SW::SHOWNOACTIVATE);
    });
}

pub(super) fn hide(window: &Window) {
    with_handle(window, |handle| {
        handle.ShowWindow(co::SW::HIDE);
    });
}

pub(super) fn activate(window: &Window) {
    with_handle(window, |handle| {
        if handle.IsWindowVisible() {
            let activated = handle.SetForegroundWindow();
            tracing::debug!(activated, "verification foreground request");
        }
    });
}
