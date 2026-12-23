//! Which videos the graphics card of a PC can decode.

/// A way of compressing video.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum VideoCodec {
    /// H.264, also called AVC.
    H264,
    /// H.265, also called HEVC.
    Hevc,
    /// VP9.
    Vp9,
    /// AV1.
    Av1,
}

/// What a decoder has to be able to do for a video.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct VideoFormat {
    /// How it is compressed.
    pub codec: VideoCodec,
    /// Ten bits per colour instead of eight.
    pub is_ten_bit: bool,
    /// Lines of the picture (1440 for 2K); `None` when nobody said.
    pub height: Option<u32>,
}

/// What decodes a video on this PC.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Decoding {
    /// The graphics card, as far as is known: the default, so a stream that does not say what it
    /// is counts as one that plays well.
    #[default]
    GraphicsCard,
    /// Only the processor: ten times the work, and too much for many laptops above 1080p.
    Processor,
}

/// Tells what decodes a video on this PC.
pub trait VideoDecoders: Send + Sync {
    /// The first question may take a moment: ask from a worker thread.
    fn decoding_of(&self, format: VideoFormat) -> Decoding;
}
