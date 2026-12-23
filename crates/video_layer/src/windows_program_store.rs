//! Hands ANGLE the programs kept from earlier runs, and keeps the ones it makes
//! (`EGL_ANDROID_blob_cache`).
#![allow(unsafe_code)]

use std::ffi::c_void;
use std::sync::{Arc, OnceLock};

use glutin::api::egl::composition::ProgramStore;

use crate::program_cache::ProgramCache;

/// The functions below get nothing but keys and programs from ANGLE, so the cache they use has to
/// be reachable for them. Set once, before the window is made.
static CACHE: OnceLock<Arc<ProgramCache>> = OnceLock::new();

/// The store ANGLE is given; it uses `cache`.
pub(crate) fn program_store(cache: ProgramCache) -> ProgramStore {
    if CACHE.set(Arc::new(cache)).is_err() {
        tracing::debug!("the window's programs already have a cache");
    }
    ProgramStore { keep, find }
}

/// `EGLSetBlobFuncANDROID`. ANGLE calls it on any thread.
unsafe extern "system" fn keep(
    key: *const c_void,
    key_size: isize,
    program: *const c_void,
    program_size: isize,
) {
    // SAFETY: ANGLE passes blocks of the sizes it names, valid until this returns.
    let (key, program) = unsafe { (block(key, key_size), block(program, program_size)) };
    if let (Some(cache), Some(key), Some(program)) = (CACHE.get(), key, program) {
        cache.keep(key, program);
    }
}

/// `EGLGetBlobFuncANDROID`: tells the size of the program kept under `key` (0 for none) and copies
/// it when `room` is enough; ANGLE asks for the size first.
unsafe extern "system" fn find(
    key: *const c_void,
    key_size: isize,
    into: *mut c_void,
    room: isize,
) -> isize {
    // SAFETY: as in `keep`.
    let key = unsafe { block(key, key_size) };
    let Some(program) = key.and_then(|key| CACHE.get()?.find(key)) else {
        return 0;
    };
    let size = isize::try_from(program.len()).unwrap_or(0);
    if !into.is_null() && size <= room {
        // SAFETY: `into` has room for `room` bytes, and memory of ANGLE's cannot overlap ours.
        unsafe { std::ptr::copy_nonoverlapping(program.as_ptr(), into.cast(), program.len()) };
    }
    size
}

/// The memory at `start`; `None` for a null block or an impossible size.
///
/// # Safety
/// `start` must be null or point to `size` bytes that stay readable and unchanged for `'a`.
unsafe fn block<'a>(start: *const c_void, size: isize) -> Option<&'a [u8]> {
    let size = usize::try_from(size).ok()?;
    // SAFETY: not null, and as large as the caller promises.
    (!start.is_null()).then(|| unsafe { std::slice::from_raw_parts(start.cast(), size) })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Calls the store the way ANGLE does.
    fn ask(key: &[u8], into: &mut [u8]) -> isize {
        let room = into.len() as isize;
        // SAFETY: both blocks live through the call and have the named sizes.
        unsafe {
            find(
                key.as_ptr().cast(),
                key.len() as isize,
                into.as_mut_ptr().cast(),
                room,
            )
        }
    }

    #[test]
    fn angle_gets_back_what_it_kept() {
        let folder = std::env::temp_dir().join(format!("cs_store_{}", std::process::id()));
        program_store(ProgramCache::open(folder.join("programs.bin")));
        let (key, program) = (b"key", b"program");
        // SAFETY: both blocks live through the calls and have the named sizes.
        unsafe {
            keep(key.as_ptr().cast(), 3, program.as_ptr().cast(), 7);
            keep(std::ptr::null(), 3, program.as_ptr().cast(), 7);
            keep(key.as_ptr().cast(), -1, program.as_ptr().cast(), 7);
            assert_eq!(find(key.as_ptr().cast(), 3, std::ptr::null_mut(), 0), 7);
            assert_eq!(find(std::ptr::null(), 0, std::ptr::null_mut(), 0), 0);
        }
        let mut small = [0; 6];
        assert_eq!(
            (ask(key, &mut small), small),
            (7, [0; 6]),
            "too small: untouched"
        );
        let mut large = [0; 9];
        assert_eq!((ask(key, &mut large), &large[..]), (7, &b"program\0\0"[..]));
        assert_eq!(ask(b"other", &mut large), 0);
        let _ = std::fs::remove_dir_all(folder);
    }
}
