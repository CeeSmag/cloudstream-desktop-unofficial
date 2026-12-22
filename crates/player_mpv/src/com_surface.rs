//! Takes hold of the picture surface mpv reports by address (Windows).
#![allow(unsafe_code)]

use player_api::PlayerSurface;
use windows_core::{IUnknown, Interface};

/// The surface at `address`, kept alive from here on. `address` must be what mpv reports as its
/// `display-swapchain` right now: [`crate::direct_output::DirectOutput`] makes sure mpv is not
/// closing that output meanwhile.
pub(crate) fn com_surface(address: usize) -> Option<PlayerSurface> {
    let raw = address as *mut std::ffi::c_void;
    // SAFETY: by this function's contract `raw` is mpv's live `IDXGISwapChain`, which is a COM
    // object; it is only borrowed to add a reference of our own, which the clone holds.
    let surface = unsafe { IUnknown::from_raw_borrowed(&raw) }?.clone();
    Some(PlayerSurface::new(surface))
}
