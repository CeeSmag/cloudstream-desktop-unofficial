//! How the app's window is drawn and whether a video may be shown behind it.

use std::path::{Path, PathBuf};

use player_api::DirectVideoHost;
use video_layer::{direct_video_host, draw_window_with_angle};

/// The graphics driver's own OpenGL draws the window instead of ANGLE: `CS_WINDOW_LIBRARY=driver`.
const LIBRARY_VARIABLE: &str = "CS_WINDOW_LIBRARY";
/// `texture` keeps the video inside the window (see `service_wiring::wants_gpu_video`).
const RENDERER_VARIABLE: &str = "CS_VIDEO_RENDERER";

/// Chooses what draws the window; call it before the window is made. Its compiled programs are kept
/// in `data_dir`, in a folder plugins cannot write to. Returns what can show a player's own surface
/// behind it.
pub fn prepare_window_graphics(data_dir: &Path) -> Option<Box<dyn DirectVideoHost>> {
    if is_set_to(LIBRARY_VARIABLE, "driver") {
        tracing::info!("the graphics driver draws the window, as asked");
        return None;
    }
    let programs = data_dir.join("cache").join("window_programs.bin");
    let library = draw_window_with_angle(&program_folder()?, programs);
    tracing::info!(?library, "what draws the window");
    if is_set_to(RENDERER_VARIABLE, "texture") {
        return None;
    }
    direct_video_host()
}

fn program_folder() -> Option<PathBuf> {
    Some(std::env::current_exe().ok()?.parent()?.to_path_buf())
}

fn is_set_to(variable: &str, wanted: &str) -> bool {
    std::env::var(variable).is_ok_and(|text| text.trim().eq_ignore_ascii_case(wanted))
}
