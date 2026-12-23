//! What the viewer should be told about the stream that plays.

/// Something about the stream the viewer should know. The
/// player screen takes them with [`crate::VideoPlayer::take_notices`] and shows each once.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlayerNotice {
    /// Separate audio files were left out: they need headers of their own, and the local stream
    /// helper that sends them could not take the stream.
    AudioFilesLeftOut {
        /// How many files were left out.
        count: usize,
    },
    /// This PC loses so many pictures of the stream that it plainly stutters. Raised at most once
    /// for a stream.
    CannotKeepUp,
}
