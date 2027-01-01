//! The newest picture of the page on the card, between the thread that hears it from the helper and
//! the UI that draws it.
//!
//! The lock is held to swap or patch the pixels, never while one side waits for the other's work. The UI
//! takes the pixels without copying them: a patch that arrives while it still has them is made in a
//! copy.

use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};

use crate::picture_header::{PictureHeader, PicturePart, PIXEL_BYTES};

/// Makes the UI look at its events soon; called on the watcher's threads.
pub(crate) type WakeUi = Box<dyn Fn() + Send + Sync>;

/// A whole picture of a page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PagePicture {
    /// Which page it shows; what the viewer does in it names this page.
    pub page: u64,
    /// In pixels.
    pub width: u32,
    /// In pixels.
    pub height: u32,
    /// Red, green and blue of every pixel, row by row from the top.
    pub rgb: Arc<Vec<u8>>,
}

/// What the UI finds when something changed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PictureNews {
    /// Ask for anything newer than this next time.
    pub serial: u64,
    /// None when no page is on the card any more.
    pub picture: Option<PagePicture>,
}

#[derive(Default)]
struct Newest {
    /// Grows with every change.
    serial: u64,
    /// The helper whose pictures count; an older one's last words do not.
    source: u64,
    picture: Option<PagePicture>,
}

/// The newest picture of the page on the card.
#[derive(Clone, Default)]
pub struct CheckPicture {
    newest: Arc<Mutex<Newest>>,
    wake: Arc<OnceLock<WakeUi>>,
}

impl CheckPicture {
    /// `wake` runs after every change.
    pub(crate) fn waking(wake: Arc<OnceLock<WakeUi>>) -> Self {
        Self {
            newest: Arc::default(),
            wake,
        }
    }

    /// The picture when it changed since `serial` (0 at first).
    pub fn newer_than(&self, serial: u64) -> Option<PictureNews> {
        let newest = self.lock();
        (newest.serial != serial).then(|| PictureNews {
            serial: newest.serial,
            picture: newest.picture.clone(),
        })
    }

    /// Where a helper that just started puts its pictures. What an earlier one showed is gone.
    pub(crate) fn new_source(&self) -> PictureSource {
        let mut newest = self.lock();
        newest.source += 1;
        let source = PictureSource {
            shown: self.clone(),
            number: newest.source,
        };
        drop(newest);
        source.take_away();
        source
    }

    fn lock(&self) -> MutexGuard<'_, Newest> {
        // Nothing panics while the lock is held; a picture half patched would be drawn over soon.
        self.newest.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// One helper's way to show pictures. Its last one goes with it.
pub(crate) struct PictureSource {
    shown: CheckPicture,
    number: u64,
}

impl PictureSource {
    /// Shows the pixels of `header`'s part. A part of a page that is not shown yet is left out: the
    /// page's first picture is a whole one.
    pub(crate) fn show(&self, header: &PictureHeader, pixels: Vec<u8>) {
        self.change(|picture| {
            if pixels.len() != header.part_bytes() {
                return false;
            }
            let (width, height) = header.size();
            if header.is_whole() {
                *picture = Some(PagePicture {
                    page: header.page(),
                    width,
                    height,
                    rgb: Arc::new(pixels),
                });
                return true;
            }
            let Some(shown) = picture.as_mut().filter(|shown| {
                shown.page == header.page() && (shown.width, shown.height) == (width, height)
            }) else {
                return false;
            };
            let rgb: &mut Vec<u8> = Arc::make_mut(&mut shown.rgb);
            patch(rgb, width, header.part(), &pixels);
            true
        });
    }

    /// No page is on the card any more.
    pub(crate) fn take_away(&self) {
        self.change(|picture| picture.take().is_some());
    }

    /// `act` says whether anything changed.
    fn change(&self, act: impl FnOnce(&mut Option<PagePicture>) -> bool) {
        let mut newest = self.shown.lock();
        if newest.source != self.number || !act(&mut newest.picture) {
            return;
        }
        newest.serial += 1;
        drop(newest);
        if let Some(wake) = self.shown.wake.get() {
            wake();
        }
    }
}

impl Drop for PictureSource {
    fn drop(&mut self) {
        self.take_away();
    }
}

/// Puts the pixels of `part` into a picture `width` pixels wide.
fn patch(picture: &mut [u8], width: u32, part: PicturePart, pixels: &[u8]) {
    let bytes = |count: u32| usize::try_from(count).unwrap_or(usize::MAX);
    let row_bytes = bytes(width).saturating_mul(PIXEL_BYTES);
    let left = bytes(part.left).saturating_mul(PIXEL_BYTES);
    let part_row = bytes(part.width).saturating_mul(PIXEL_BYTES);
    if row_bytes == 0 || part_row == 0 {
        return;
    }
    let rows = picture.chunks_exact_mut(row_bytes).skip(bytes(part.top));
    for (row, new) in rows.zip(pixels.chunks_exact(part_row)) {
        if let Some(old) = row.get_mut(left..left.saturating_add(part_row)) {
            old.copy_from_slice(new);
        }
    }
}

#[cfg(test)]
#[path = "check_picture_tests.rs"]
mod tests;
