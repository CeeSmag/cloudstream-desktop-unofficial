//! Shows a player's own picture surface behind the app's window (Windows).
//!
//! The window is drawn by ANGLE (OpenGL ES on Direct3D 11, shipped next to the program) with an
//! alpha channel, and Windows composes it over the player's surface. A picture then goes from the
//! decoder to the screen without passing through the app: no copy, no redraw of the window, and a
//! busy interface cannot hold it up. On other systems, or without the ANGLE files, nothing here
//! has an effect and the app draws the video itself.
//!
//! [`pc_decoders`] tells which streams the graphics card can decode.

#[cfg(windows)]
mod decoders;
#[cfg(windows)]
mod program_cache;
mod window_library;
#[cfg(windows)]
mod windows_decoders;
#[cfg(windows)]
mod windows_layer;
#[cfg(windows)]
mod windows_program_store;

use std::sync::Arc;

use player_api::{DirectVideoHost, VideoDecoders};

pub use window_library::{draw_window_with_angle, WindowLibrary};

/// What puts the player's surface behind the window on this system; `None` where that is not
/// possible at all.
pub fn direct_video_host() -> Option<Box<dyn DirectVideoHost>> {
    #[cfg(windows)]
    return Some(Box::new(windows_layer::WindowsLayer::default()));
    #[cfg(not(windows))]
    None
}

/// Which videos this PC's graphics card decodes; `None` where the system does not tell.
pub fn pc_decoders() -> Option<Arc<dyn VideoDecoders>> {
    #[cfg(windows)]
    return Some(decoders::pc_decoders());
    #[cfg(not(windows))]
    None
}
