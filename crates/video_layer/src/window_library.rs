//! Which library draws the app's window.

use std::path::{Path, PathBuf};

#[cfg(windows)]
use crate::{program_cache::ProgramCache, windows_program_store::program_store};

/// The two files of ANGLE, next to the program.
const ANGLE_FILES: [&str; 2] = ["libEGL.dll", "libGLESv2.dll"];

/// What the window will be drawn with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WindowLibrary {
    /// The files shipped with the app.
    Angle,
    /// The graphics driver's own OpenGL, as before.
    Driver,
}

/// Makes the app's window draw through the ANGLE files in `folder`, when both are there. Call it
/// before the first window is made. If ANGLE does not start on this PC the driver is used.
/// `programs` is the file that keeps the window's compiled programs for the next start.
pub fn draw_window_with_angle(folder: &Path, programs: PathBuf) -> WindowLibrary {
    if !cfg!(windows) || !ANGLE_FILES.iter().all(|file| folder.join(file).is_file()) {
        return WindowLibrary::Driver;
    }
    // By full path: a file of that name elsewhere on the PC is never taken.
    #[cfg(windows)]
    {
        let store = program_store(ProgramCache::open(programs));
        glutin::api::egl::composition::use_library(&folder.join(ANGLE_FILES[0]), store);
    }
    #[cfg(not(windows))]
    drop(programs);
    WindowLibrary::Angle
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str, files: &[&str]) -> std::path::PathBuf {
        let folder =
            std::env::temp_dir().join(format!("cs_video_layer_{name}_{}", std::process::id()));
        std::fs::create_dir_all(&folder).expect("folder");
        for file in files {
            std::fs::write(folder.join(file), b"").expect("file");
        }
        folder
    }

    #[test]
    fn without_both_files_the_driver_draws_the_window() {
        for (name, files) in [("none", &[][..]), ("one", &ANGLE_FILES[..1])] {
            let folder = folder(name, files);
            assert_eq!(
                draw_window_with_angle(&folder, folder.join("programs")),
                WindowLibrary::Driver
            );
            std::fs::remove_dir_all(folder).expect("cleaned");
        }
    }

    #[test]
    fn with_both_files_windows_uses_them() {
        let folder = folder("both", &ANGLE_FILES);
        let wanted = if cfg!(windows) {
            WindowLibrary::Angle
        } else {
            WindowLibrary::Driver
        };
        assert_eq!(
            draw_window_with_angle(&folder, folder.join("programs")),
            wanted
        );
        std::fs::remove_dir_all(folder).expect("cleaned");
    }
}
