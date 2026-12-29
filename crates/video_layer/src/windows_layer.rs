//! The player's surface as a DirectComposition visual below the app's own.
#![allow(unsafe_code)]

use std::cell::RefCell;

use player_api::{DirectVideoHost, PlayerError, PlayerSurface};
use windows::core::{IUnknown, Interface};
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::DirectComposition::{
    DCompositionCreateDevice2, IDCompositionDesktopDevice, IDCompositionTarget,
    IDCompositionVisual, DCOMPOSITION_BITMAP_INTERPOLATION_MODE_LINEAR,
};

/// The visual that holds the player's surface; all of it lives on the window's thread.
#[derive(Default)]
pub(crate) struct WindowsLayer {
    shown: RefCell<Option<Shown>>,
}

struct Shown {
    device: IDCompositionDesktopDevice,
    // Dropping the target takes its visual off the window.
    target: IDCompositionTarget,
    visual: IDCompositionVisual,
    /// Keeps the player's surface for as long as Windows shows it.
    _surface: PlayerSurface,
}

impl DirectVideoHost for WindowsLayer {
    fn is_usable(&self) -> bool {
        glutin::api::egl::composition::is_composed()
    }

    fn show(&self, window: isize, surface: &PlayerSurface) -> Result<(), PlayerError> {
        self.hide();
        let shown = compose(window, surface).map_err(|error| PlayerError::Command {
            command: "show the video behind the window".to_owned(),
            reason: error.to_string(),
        })?;
        *self.shown.borrow_mut() = Some(shown);
        Ok(())
    }

    fn enlarge(&self, times: f32) {
        let shown = self.shown.borrow();
        let Some(shown) = shown.as_ref() else {
            return;
        };
        if let Err(error) = scale(shown, times) {
            tracing::warn!(%error, times, "the video could not be shown larger than it is drawn");
        }
    }

    fn hide(&self) {
        let Some(shown) = self.shown.borrow_mut().take() else {
            return;
        };
        // SAFETY: both objects are alive and used on the thread that made them; a target without a
        // root shows nothing, and committing hands that change to Windows.
        let cleared = unsafe {
            shown
                .target
                .SetRoot(None::<&IDCompositionVisual>)
                .and_then(|()| shown.device.Commit())
        };
        if let Err(error) = cleared {
            tracing::warn!(%error, "the video could not be taken off the window");
        }
    }
}

/// Puts `surface` below the window's own drawing: ANGLE composes the window on the target above
/// the window's content (`topmost`), this one is the target below it.
fn compose(window: isize, surface: &PlayerSurface) -> windows::core::Result<Shown> {
    let content: &IUnknown = surface.get().ok_or_else(windows::core::Error::empty)?;
    // SAFETY: plain COM calls on objects made here. `window` is a window of this thread or Windows
    // refuses it with an error, and `content` is a live COM object that Windows refuses likewise
    // when it is not something it can compose.
    unsafe {
        let device: IDCompositionDesktopDevice = DCompositionCreateDevice2(None::<&IUnknown>)?;
        let target = device.CreateTargetForHwnd(HWND(window as *mut _), false)?;
        let visual: IDCompositionVisual = device.CreateVisual()?.cast()?;
        visual.SetContent(content)?;
        // For `scale`: Microsoft documents repeated pixels as what happens without this. At its own
        // size the picture stays the same to the last bit.
        visual.SetBitmapInterpolationMode(DCOMPOSITION_BITMAP_INTERPOLATION_MODE_LINEAR)?;
        target.SetRoot(&visual)?;
        device.Commit()?;
        Ok(Shown {
            device,
            target,
            visual,
            _surface: surface.clone(),
        })
    }
}

/// Windows enlarges the surface while it composes the window.
fn scale(shown: &Shown, times: f32) -> windows::core::Result<()> {
    // SAFETY: plain COM calls on live objects, on the thread that made them; the visual keeps its
    // own reference to the transform.
    unsafe {
        let transform = shown.device.CreateScaleTransform()?;
        transform.SetScaleX2(times)?;
        transform.SetScaleY2(times)?;
        shown.visual.SetTransform(&transform)?;
        shown.device.Commit()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn something_that_is_no_surface_is_refused_and_nothing_is_shown() {
        let layer = WindowsLayer::default();
        assert!(layer.show(0, &PlayerSurface::new("not a surface")).is_err());
        assert!(layer.shown.borrow().is_none());
        layer.enlarge(1.5);
        layer.hide();
    }

    #[test]
    fn a_window_is_not_composed_until_one_was_made_that_way() {
        assert!(!WindowsLayer::default().is_usable());
    }
}
