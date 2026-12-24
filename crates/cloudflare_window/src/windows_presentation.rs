//! Windows presentation under the foreground permission granted by CloudStream.
use tao::{platform::windows::WindowExtWindows, window::Window};
use winsafe::{co, prelude::*, GetSystemMetrics, HMONITOR, HWND, RECT};

use crate::window_place::{Screens, Spot};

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

/// The smallest box around all screens.
pub(super) fn screens() -> Screens {
    let left = GetSystemMetrics(co::SM::XVIRTUALSCREEN);
    let top = GetSystemMetrics(co::SM::YVIRTUALSCREEN);
    let right = left.saturating_add(GetSystemMetrics(co::SM::CXVIRTUALSCREEN));
    let bottom = top.saturating_add(GetSystemMetrics(co::SM::CYVIRTUALSCREEN));
    (left, top, right, bottom)
}

/// True when Windows counts both places to the same screen: the one they are on or closest to.
pub(super) fn is_same_screen(one: Spot, other: Spot) -> bool {
    let screen = |(left, top, width, height): Spot| {
        let area = RECT {
            left,
            top,
            right: left.saturating_add_unsigned(width),
            bottom: top.saturating_add_unsigned(height),
        };
        HMONITOR::MonitorFromRect(area, co::MONITOR::DEFAULTTONEAREST)
    };
    screen(one) == screen(other)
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
