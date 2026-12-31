//! libmpv implementation of the `VideoPlayer` contract (loaded at runtime).
#![deny(unsafe_code)]

mod audio_attacher;
mod cache_limits;
mod cached_ranges;
mod chapter_reader;
#[cfg(windows)]
mod com_surface;
mod diagnostics_timer;
mod direct_output;
mod event_worker;
mod external_tracks;
mod frame_renderer;
mod health_watch;
mod hwdec_problem;
mod kept_tracks;
mod late_pictures;
mod length_watch;
mod libmpv_locator;
mod load_gate;
mod load_tracker;
mod loadfile_log;
mod log_burst;
mod mpv_api;
mod mpv_event;
mod mpv_gl_output;
mod mpv_log;
mod mpv_option_format;
mod mpv_player;
mod mpv_render_api;
mod picture_size;
mod playback_diagnostics;
mod playback_health;
mod playback_relief;
mod player_configuration;
mod preferred_audio;
mod preferred_subtitles;
mod sound_watch;
mod status_tracker;
mod stream_notice;
mod subtitle_delay;
mod track_keeping;
mod track_reader;
mod track_refresh;
mod video_outputs;

pub use libmpv_locator::{auto_detect_player, locate_libmpv, probe_libmpv};
pub use mpv_player::{MpvPlayer, PlayerOptions};
