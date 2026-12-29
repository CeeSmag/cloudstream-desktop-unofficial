//! What happens to pictures that are decoded a little too late, when the processor decodes them.
//!
//! mpv leaves such pictures out. A processor that is only just too slow has then done all the
//! work for nothing: it decodes nearly every picture, a few milliseconds late each, and hardly any
//! is shown. Shown late instead, the video moves far more smoothly, and mpv skips decoding pictures
//! no other one needs whenever the sound gets ahead. Where even that is not enough, late ones are
//! left out until sound and picture are together again.
//!
//! A PC that keeps up has no late pictures, so nothing changes for it. Pure: `health_watch` reads
//! the player and carries out the answer.

/// The sound may be this far ahead (seconds) before late pictures are left out to catch up: about
/// where a viewer starts to notice lips that do not match.
const OUT_OF_STEP: f64 = 0.15;
/// The sound and the picture are together again.
const IN_STEP: f64 = 0.05;

/// How late pictures are treated.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum LatePictures {
    /// The graphics card decodes, which it does in time or not at all: mpv's own way.
    #[default]
    LeaveOut,
    /// The processor decodes: every decoded picture is shown.
    Show,
    /// The processor decodes and the sound got ahead: late ones are left out to catch up.
    CatchUp,
}

impl LatePictures {
    /// mpv's name for it (`--framedrop`).
    pub(crate) fn framedrop(self) -> &'static str {
        match self {
            Self::LeaveOut => "vo",
            Self::Show => "decoder",
            Self::CatchUp => "decoder+vo",
        }
    }

    /// How to go on, with the sound `sound_ahead` seconds ahead of the picture (`None`: no sound, or
    /// nothing plays yet).
    pub(crate) fn next(self, on_processor: bool, sound_ahead: Option<f64>) -> Self {
        if !on_processor {
            return Self::LeaveOut;
        }
        match (self, sound_ahead) {
            (_, None) => self,
            (Self::Show, Some(ahead)) if ahead > OUT_OF_STEP => Self::CatchUp,
            (Self::Show, Some(_)) => Self::Show,
            (_, Some(ahead)) if ahead < IN_STEP => Self::Show,
            (_, Some(_)) => Self::CatchUp,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::LatePictures::{CatchUp, LeaveOut, Show};

    #[test]
    fn a_graphics_card_that_decodes_is_left_to_mpv() {
        for now in [LeaveOut, Show, CatchUp] {
            for ahead in [None, Some(0.0), Some(2.0)] {
                assert_eq!(now.next(false, ahead), LeaveOut);
            }
        }
        assert_eq!(LeaveOut.framedrop(), "vo", "mpv's default");
    }

    #[test]
    fn late_pictures_are_shown_until_the_sound_is_too_far_ahead() {
        let cases = [
            (LeaveOut, None, LeaveOut),
            (LeaveOut, Some(0.0), Show),
            (LeaveOut, Some(-0.2), Show),
            (LeaveOut, Some(0.8), CatchUp),
            (Show, Some(0.14), Show),
            (Show, None, Show),
            (Show, Some(0.16), CatchUp),
            (CatchUp, Some(0.14), CatchUp),
            (CatchUp, Some(0.06), CatchUp),
            (CatchUp, Some(0.04), Show),
        ];
        for (now, ahead, expected) in cases {
            assert_eq!(now.next(true, ahead), expected, "{now:?} at {ahead:?}");
        }
    }

    #[test]
    fn an_unknown_figure_changes_nothing() {
        assert_eq!(Show.next(true, Some(f64::NAN)), Show);
        assert_eq!(CatchUp.next(true, Some(f64::NAN)), CatchUp);
    }
}
