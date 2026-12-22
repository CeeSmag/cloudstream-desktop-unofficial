//! CloudStream change (not part of glutin): a window drawn by the EGL library
//! the app ships (ANGLE), composed by Windows with its alpha channel, so that
//! something else (a video) can show through from behind it.
//!
//! Nothing here has an effect until [`use_library`] is called, before the
//! first window is made.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use glutin_egl_sys::egl;
use glutin_egl_sys::egl::types::{EGLAttrib, EGLSurface, EGLint};
use once_cell::sync::OnceCell;

use super::config::Config;
use super::display::{Display, EglDisplay};
use super::surface::NativeWindow;

/// `EGL_DIRECT_COMPOSITION_ANGLE` of `EGL_ANGLE_direct_composition`.
const DIRECT_COMPOSITION: EGLAttrib = 0x33A5;

static LIBRARY: OnceCell<PathBuf> = OnceCell::new();
static IS_COMPOSED: AtomicBool = AtomicBool::new(false);

/// Makes new windows draw through the EGL library at `path`, tried before the
/// driver's own OpenGL. Only the first call counts.
pub fn use_library(path: &Path) {
    let _ = LIBRARY.set(path.to_owned());
}

/// Whether the last window surface is composed with its alpha channel.
pub fn is_composed() -> bool {
    IS_COMPOSED.load(Ordering::SeqCst)
}

pub(crate) fn library() -> Option<&'static Path> {
    LIBRARY.get().map(PathBuf::as_path)
}

/// A composed surface, or `None` when that was not asked for or is not
/// possible: the caller then makes an ordinary one.
///
/// # Safety
/// `native_window` must be a live window.
pub(super) unsafe fn create_surface(
    display: &Display,
    config: &Config,
    attrs: &[EGLAttrib],
    native_window: &NativeWindow,
) -> Option<EGLSurface> {
    library()?;
    let egl = display.inner.egl;
    let config = *config.inner.raw;
    let wanted = attrs.iter().copied().chain([
        DIRECT_COMPOSITION,
        egl::TRUE as EGLAttrib,
        egl::NONE as EGLAttrib,
    ]);
    let surface = match display.inner.raw {
        EglDisplay::Khr(raw) => {
            let attrs: Vec<EGLAttrib> = wanted.collect();
            let window = native_window.as_platform_window();
            unsafe { egl.CreatePlatformWindowSurface(raw, config, window, attrs.as_ptr()) }
        },
        EglDisplay::Ext(raw) => {
            let attrs: Vec<EGLint> = wanted.map(|attr| attr as EGLint).collect();
            let window = native_window.as_platform_window();
            unsafe { egl.CreatePlatformWindowSurfaceEXT(raw, config, window, attrs.as_ptr()) }
        },
        EglDisplay::Legacy(raw) => {
            let attrs: Vec<EGLint> = wanted.map(|attr| attr as EGLint).collect();
            let window = native_window.as_native_window();
            unsafe { egl.CreateWindowSurface(raw, config, window, attrs.as_ptr()) }
        },
    };
    let is_made = surface != egl::NO_SURFACE;
    if !is_made {
        // Clears the error, so the ordinary attempt is not blamed for it.
        let _ = super::check_error();
    }
    IS_COMPOSED.store(is_made, Ordering::SeqCst);
    is_made.then_some(surface)
}
