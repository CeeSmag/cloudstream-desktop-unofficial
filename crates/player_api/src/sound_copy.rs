/// A stretch of the open stream's sound, from the audio track that plays.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SoundCopy {
    /// The film time of the first sample, in milliseconds.
    pub start_ms: i64,
    /// Mono samples, [`SoundCopy::SAMPLE_RATE`] a second.
    pub samples: Vec<i16>,
}

impl SoundCopy {
    /// Samples per second: what voice detectors listen to.
    pub const SAMPLE_RATE: u32 = 16_000;
}
