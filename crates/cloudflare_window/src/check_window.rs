//! What a check's browser is in: a window of the system, or on Linux also one that is on no screen and
//! whose picture the app draws in its card.

use cloudflare_bridge::{CardPlacement, PageInput};
use tao::event_loop::EventLoopWindowTarget;
use tao::window::{Window, WindowBuilder, WindowId};

use crate::helper_events::HelperEvent;
#[cfg(target_os = "linux")]
use crate::picture_window::PictureWindow;

/// A check's window.
#[cfg(target_os = "linux")]
pub(crate) enum CheckWindow {
    /// A window of its own, which the system shows.
    Own(Box<Window>),
    /// The app shows its picture.
    Picture(PictureWindow),
}

#[cfg(not(target_os = "linux"))]
pub(crate) type CheckWindow = Window;

#[cfg(target_os = "linux")]
impl CheckWindow {
    pub(crate) fn set_visible(&self, is_visible: bool) {
        match self {
            Self::Own(window) => window.set_visible(is_visible),
            Self::Picture(picture) => picture.set_open(is_visible),
        }
    }

    pub(crate) fn inner_size(&self) -> tao::dpi::PhysicalSize<u32> {
        match self {
            Self::Own(window) => window.inner_size(),
            Self::Picture(picture) => picture.size().into(),
        }
    }

    /// The page in a picture takes the keyboard when the viewer clicks into it.
    pub(crate) fn set_focus(&self) {
        if let Self::Own(window) = self {
            window.set_focus();
        }
    }

    /// A page that is new in the window. The system makes one in a window of its own as large as others.
    pub(crate) fn fit_page(&self, view: &webkit2gtk::WebView) {
        if let Self::Picture(picture) = self {
            picture.fit_page(view);
        }
    }

    /// Where the browser goes.
    pub(crate) fn container(&self) -> Result<gtk::Box, String> {
        use tao::platform::unix::WindowExtUnix;
        match self {
            Self::Own(window) => window
                .default_vbox()
                .cloned()
                .ok_or_else(|| "the window has no GTK container".to_owned()),
            Self::Picture(picture) => Ok(picture.container()),
        }
    }
}

/// Opens the window for a check of `host`, out of sight for now.
pub(crate) fn open_window(
    target: &EventLoopWindowTarget<HelperEvent>,
    card: Option<CardPlacement>,
    host: &str,
) -> Result<CheckWindow, String> {
    #[cfg(target_os = "linux")]
    if let Some(picture) = card.as_ref().and_then(PictureWindow::for_card) {
        return Ok(CheckWindow::Picture(picture));
    }
    let window = shaped(WindowBuilder::new(), card)
        .with_title(format!("Verify {host} — CloudStream"))
        .with_focused(false)
        .with_visible(false)
        .build(target)
        .map_err(|error| format!("cannot open a verification window: {error}"))?;
    #[cfg(target_os = "linux")]
    let window = CheckWindow::Own(Box::new(window));
    Ok(window)
}

/// Gives a window the shape of the card: no frame, and owned by the app's window, so it stays in
/// front of it, is minimised with it and has no taskbar button.
fn shaped(builder: WindowBuilder, card: Option<CardPlacement>) -> WindowBuilder {
    let Some(card) = card else {
        return builder.with_inner_size(tao::dpi::LogicalSize::new(960.0, 720.0));
    };
    let builder = builder.with_inner_size(tao::dpi::PhysicalSize::new(card.width, card.height));
    #[cfg(windows)]
    if let cloudflare_bridge::CardHost::AppWindow(owner) = card.host {
        use tao::platform::windows::WindowBuilderExtWindows;
        return builder
            .with_decorations(false)
            .with_undecorated_shadow(false)
            .with_resizable(false)
            .with_skip_taskbar(true)
            .with_owner_window(owner);
    }
    builder
}

/// The number the system tells events of this window by; None for a picture, which has none.
pub(crate) fn id_of(window: &CheckWindow) -> Option<WindowId> {
    #[cfg(target_os = "linux")]
    return match window {
        CheckWindow::Own(window) => Some(window.id()),
        CheckWindow::Picture(_) => None,
    };
    #[cfg(not(target_os = "linux"))]
    Some(window.id())
}

/// Hands on what the viewer did in the picture of this window's page; false when they saw another one.
pub(crate) fn take_input(window: &CheckWindow, input: &PageInput) -> bool {
    #[cfg(target_os = "linux")]
    return matches!(window, CheckWindow::Picture(picture) if picture.take_input(input));
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (window, input);
        false
    }
}
