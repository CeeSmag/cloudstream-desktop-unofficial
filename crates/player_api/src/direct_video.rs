//! Video the player presents on a surface of its own, which the system composes behind the app's
//! window: a picture never passes through the app, so a busy interface cannot hold it up and
//! nothing is drawn twice (`docs/MEMORY.md`, "Direct video").

use std::any::Any;
use std::rc::Rc;

use crate::PlayerError;

/// The surface a player presents its pictures on. What is inside depends on the system (on Windows
/// a COM object, the swap chain); it stays alive as long as this value does.
#[derive(Clone)]
pub struct PlayerSurface(Rc<dyn Any>);

impl PlayerSurface {
    /// Wraps the system's own surface object.
    pub fn new(surface: impl Any) -> Self {
        Self(Rc::new(surface))
    }

    /// The system's surface object, when it is a `T`.
    pub fn get<T: Any>(&self) -> Option<&T> {
        self.0.downcast_ref()
    }
}

/// A player that presents on a surface of its own.
pub trait DirectVideoTarget: Send + Sync {
    /// The surface, once the player made it. Never waits for the player.
    fn surface(&self) -> Option<PlayerSurface>;

    /// How many times larger than the player drew it the surface is to be shown: more than 1 while
    /// the graphics card is too slow to draw pictures as large as the window.
    fn enlargement(&self) -> f32 {
        1.0
    }

    /// Tells the player its surface cannot be shown: it goes on with its other output, at the same
    /// place in the video. The target is of no use afterwards.
    fn give_up(&self, reason: &str);
}

/// Puts a player's surface behind the app's window. Used on the thread that owns the window.
pub trait DirectVideoHost {
    /// Whether the app's window lets what is behind it through. Known once the window draws.
    fn is_usable(&self) -> bool;

    /// Shows `surface` behind everything the app draws in the window with this system handle, in
    /// place of any surface shown before.
    fn show(&self, window: isize, surface: &PlayerSurface) -> Result<(), PlayerError>;

    /// Shows the surface `times` larger than it is, from the window's top left corner.
    fn enlarge(&self, times: f32);

    /// Takes the surface away again.
    fn hide(&self);
}
