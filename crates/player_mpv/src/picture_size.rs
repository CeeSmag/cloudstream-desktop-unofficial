//! At what size mpv draws the pictures. Normally that is the window's own size. A graphics card
//! too slow for it draws them smaller, and the system enlarges them while it composes the window, which
//! it has to do at any size (`playback_relief` decides when).

use std::sync::{Mutex, MutexGuard, PoisonError};

/// How much smaller, per side: a 4K window is drawn at 1440p, less than half the work.
const REDUCTION: f32 = 1.5;
/// A window with fewer lines is always drawn at its own size: it costs little already, and a
/// smaller picture would look poor.
const FEWEST_LINES: u32 = 900;

/// The size of the pictures, shared by the thread that owns the window and the one that watches
/// how well the video plays.
#[derive(Default)]
pub(crate) struct PictureSize {
    state: Mutex<State>,
}

#[derive(Debug, Default, Clone, Copy, PartialEq)]
struct State {
    window: (u32, u32),
    wants_smaller: bool,
    /// The output can show a picture larger than it was drawn.
    can_enlarge: bool,
}

impl State {
    fn can_be_smaller(self) -> bool {
        self.can_enlarge && self.window.1 >= FEWEST_LINES
    }

    fn enlargement(self) -> f32 {
        if self.wants_smaller && self.can_be_smaller() {
            REDUCTION
        } else {
            1.0
        }
    }

    fn drawn(self) -> (u32, u32) {
        let shrink = |side: u32| (side as f32 / self.enlargement()).ceil() as u32;
        (shrink(self.window.0), shrink(self.window.1))
    }
}

impl PictureSize {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Whether the output in use can show a picture larger than it was drawn.
    pub(crate) fn set_can_enlarge(&self, can_enlarge: bool) {
        self.lock().can_enlarge = can_enlarge;
    }

    /// The window has this size now.
    pub(crate) fn set_window(&self, width: u32, height: u32) {
        self.lock().window = (width, height);
    }

    /// Draw smaller pictures than the window from now on, or full ones again.
    pub(crate) fn set_smaller(&self, wants_smaller: bool) {
        self.lock().wants_smaller = wants_smaller;
    }

    /// Whether drawing smaller would change anything for this window.
    pub(crate) fn can_be_smaller(&self) -> bool {
        self.lock().can_be_smaller()
    }

    /// The size to draw at.
    pub(crate) fn drawn(&self) -> (u32, u32) {
        self.lock().drawn()
    }

    /// How many times larger than it was drawn a picture is shown.
    pub(crate) fn enlargement(&self) -> f32 {
        self.lock().enlargement()
    }

    /// Hands the size to `tell`, again when it changed meanwhile, so that the last one `tell` hears
    /// is the right one whichever thread is faster. No lock is held while it runs.
    pub(crate) fn hand_over(&self, tell: impl Fn((u32, u32))) {
        loop {
            let size = self.drawn();
            tell(size);
            if self.drawn() == size {
                return;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn size(width: u32, height: u32) -> PictureSize {
        let size = PictureSize::default();
        size.set_can_enlarge(true);
        size.set_window(width, height);
        size
    }

    #[test]
    fn pictures_have_the_windows_size_until_smaller_ones_are_wanted() {
        let size = size(3840, 2160);
        assert_eq!((size.drawn(), size.enlargement()), ((3840, 2160), 1.0));
        size.set_smaller(true);
        assert_eq!((size.drawn(), size.enlargement()), ((2560, 1440), 1.5));
        size.set_smaller(false);
        assert_eq!((size.drawn(), size.enlargement()), ((3840, 2160), 1.0));
    }

    #[test]
    fn a_smaller_picture_still_covers_an_odd_window() {
        let size = size(1921, 1081);
        size.set_smaller(true);
        assert_eq!(size.drawn(), (1281, 721));
    }

    #[test]
    fn a_small_window_is_never_drawn_smaller() {
        let size = size(1366, 768);
        assert!(!size.can_be_smaller());
        size.set_smaller(true);
        assert_eq!((size.drawn(), size.enlargement()), ((1366, 768), 1.0));
        size.set_window(1920, 1080);
        assert!(size.can_be_smaller());
        assert_eq!(size.drawn(), (1280, 720), "the wish is kept");
    }

    #[test]
    fn an_output_that_cannot_enlarge_gets_full_pictures() {
        let size = size(3840, 2160);
        size.set_smaller(true);
        size.set_can_enlarge(false);
        assert!(!size.can_be_smaller());
        assert_eq!(size.drawn(), (3840, 2160));
    }

    /// Race test: the window is resized while the other thread changes what is wanted. Whoever is
    /// last, the player ends up with the size that counts.
    #[test]
    fn the_last_size_handed_over_is_the_right_one() {
        for round in 0..2_000_u32 {
            let size = size(1920, 1080);
            let told = Mutex::new((0, 0));
            let tell = |drawn| {
                std::thread::yield_now();
                *told.lock().expect("told") = drawn;
            };
            std::thread::scope(|scope| {
                scope.spawn(|| {
                    size.set_window(2560 + round, 1440);
                    size.hand_over(tell);
                });
                scope.spawn(|| {
                    size.set_smaller(true);
                    size.hand_over(tell);
                });
            });
            assert_eq!(*told.lock().expect("told"), size.drawn(), "round {round}");
        }
    }
}
