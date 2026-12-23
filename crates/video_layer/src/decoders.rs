//! Which videos this PC's graphics card decodes, asked once and remembered.

use std::sync::{Arc, OnceLock};

use player_api::{Decoding, VideoCodec, VideoDecoders, VideoFormat};

/// One thing the graphics card can do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Decoder {
    pub(crate) codec: VideoCodec,
    pub(crate) is_ten_bit: bool,
    /// The largest picture it takes, in lines.
    pub(crate) max_height: u32,
}

/// Asks the system what the graphics card decodes; empty when it does not say.
type Ask = fn() -> Vec<Decoder>;

/// [`VideoDecoders`] of this PC.
struct PcDecoders {
    ask: Ask,
    decoders: OnceLock<Vec<Decoder>>,
}

impl VideoDecoders for PcDecoders {
    fn decoding_of(&self, format: VideoFormat) -> Decoding {
        // Everyone who asks meanwhile waits for the first answer: it takes tens of milliseconds.
        judge(self.decoders.get_or_init(self.ask), format)
    }
}

/// What this PC decodes, where the system tells (Windows).
pub fn pc_decoders() -> Option<Arc<dyn VideoDecoders>> {
    #[cfg(windows)]
    return Some(Arc::new(PcDecoders {
        ask: crate::windows_decoders::decoders_of_this_pc,
        decoders: OnceLock::new(),
    }));
    #[cfg(not(windows))]
    None
}

/// A PC that says nothing at all is taken to manage everything: nothing is ranked down on a guess.
fn judge(decoders: &[Decoder], format: VideoFormat) -> Decoding {
    let can_decode = |decoder: &Decoder| {
        decoder.codec == format.codec
            && decoder.is_ten_bit == format.is_ten_bit
            && format.height.unwrap_or(0) <= decoder.max_height
    };
    if decoders.is_empty() || decoders.iter().any(can_decode) {
        Decoding::GraphicsCard
    } else {
        Decoding::Processor
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;

    /// An older laptop: H.264 up to 4K, HEVC in eight bits up to 1080p.
    fn older_laptop() -> Vec<Decoder> {
        let decoder = |codec, max_height| Decoder {
            codec,
            is_ten_bit: false,
            max_height,
        };
        vec![
            decoder(VideoCodec::H264, 2160),
            decoder(VideoCodec::Hevc, 1080),
        ]
    }

    fn format(codec: VideoCodec, is_ten_bit: bool, height: Option<u32>) -> VideoFormat {
        VideoFormat {
            codec,
            is_ten_bit,
            height,
        }
    }

    #[test]
    fn the_processor_takes_what_the_graphics_card_cannot() {
        let cases = [
            (VideoCodec::H264, false, Some(1440), Decoding::GraphicsCard),
            (VideoCodec::H264, true, Some(1080), Decoding::Processor),
            (VideoCodec::H264, false, Some(4320), Decoding::Processor),
            (VideoCodec::Hevc, false, Some(1080), Decoding::GraphicsCard),
            (VideoCodec::Hevc, false, Some(1440), Decoding::Processor),
            (VideoCodec::Hevc, false, None, Decoding::GraphicsCard),
            (VideoCodec::Av1, false, None, Decoding::Processor),
        ];
        for (codec, is_ten_bit, height, expected) in cases {
            let format = format(codec, is_ten_bit, height);
            assert_eq!(judge(&older_laptop(), format), expected, "{format:?}");
        }
    }

    #[test]
    fn a_pc_that_says_nothing_ranks_nothing_down() {
        let av1 = format(VideoCodec::Av1, true, Some(2160));
        assert_eq!(judge(&[], av1), Decoding::GraphicsCard);
    }

    /// Race test: the workers that check streams all ask at once; the system is asked only once and
    /// everybody gets its answer.
    #[test]
    fn many_questions_at_once_ask_the_system_once() {
        static ASKED: AtomicUsize = AtomicUsize::new(0);
        fn ask() -> Vec<Decoder> {
            ASKED.fetch_add(1, Ordering::SeqCst);
            std::thread::sleep(std::time::Duration::from_millis(1));
            older_laptop()
        }
        for round in 1..=100 {
            let decoders = PcDecoders {
                ask,
                decoders: OnceLock::new(),
            };
            std::thread::scope(|scope| {
                for _ in 0..6 {
                    scope.spawn(|| {
                        let av1 = format(VideoCodec::Av1, false, Some(1080));
                        assert_eq!(decoders.decoding_of(av1), Decoding::Processor);
                    });
                }
            });
            assert_eq!(ASKED.load(Ordering::SeqCst), round);
        }
    }
}
