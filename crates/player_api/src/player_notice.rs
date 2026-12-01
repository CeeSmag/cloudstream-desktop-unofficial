//! What the viewer should be told about the stream that was just opened.

/// Something about the stream the viewer should know, raised while it was being opened. The
/// player screen takes them with [`crate::VideoPlayer::take_notices`] and shows each once.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlayerNotice {
    /// Separate audio files were left out: they need headers of their own, and the local stream
    /// helper that sends them could not take the stream.
    AudioFilesLeftOut {
        /// How many files were left out.
        count: usize,
    },
}
