//! Player-neutral contract: what the app asks of a video player and what it reports back.
#![forbid(unsafe_code)]

mod cache_limits;
mod chapter;
mod direct_video;
mod gl_video_target;
mod language;
mod media_track;
mod playback_request;
mod playback_status;
mod player_error;
mod player_notice;
mod sound_copy;
mod subtitle_delay;
mod video_decoding;
mod video_frame;
mod video_player;

pub use cache_limits::CacheLimits;
pub use chapter::Chapter;
pub use direct_video::{DirectVideoHost, DirectVideoTarget, PlayerSurface};
pub use gl_video_target::{GlLoader, GlPicture, GlVideoTarget};
pub use language::{all_languages, find_language, Language, ENGLISH};
pub use media_track::{MediaTrack, TrackKind};
pub use playback_request::{
    describe_languages, AudioSource, PlaybackRequest, Seeking, StreamKind, SubtitleSource,
};
pub use playback_status::{PlaybackState, PlaybackStatus, TimeRange};
pub use player_error::PlayerError;
pub use player_notice::PlayerNotice;
pub use sound_copy::SoundCopy;
pub use subtitle_delay::SubtitleDelay;
pub use video_decoding::{Decoding, VideoCodec, VideoDecoders, VideoFormat};
pub use video_frame::VideoFrame;
pub use video_player::VideoPlayer;
