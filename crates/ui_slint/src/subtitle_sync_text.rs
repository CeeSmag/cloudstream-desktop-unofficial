//! The words for the automatic subtitle sync: what it does, and why it left the subtitles alone.
//! Every reason says what the viewer can do now.

use app_services::{SyncOutcome, SyncRefusal, SyncStage};

/// Why there is nothing to press for a subtitle inside the video.
pub(crate) const INSIDE_VIDEO_TEXT: &str =
    "This subtitle is part of the video, so it cannot be synced by itself. Use the steps below.";

pub(crate) const fn stage_text(stage: SyncStage) -> &'static str {
    match stage {
        SyncStage::Listening => "Listening to the film…",
        SyncStage::ListeningToMore => "Listening to more of the film…",
        SyncStage::WhileWatching => "No sure match yet. It goes on listening while you watch.",
    }
}

/// What the panel says after a sync, and whether it is a refusal. `None` after a stop.
pub(crate) const fn outcome_text(outcome: SyncOutcome) -> Option<(&'static str, bool)> {
    match outcome {
        SyncOutcome::Moved(_) => Some(("Moved to where people speak.", false)),
        SyncOutcome::InTime => Some(("The subtitles are in time already.", false)),
        SyncOutcome::Refused(refusal) => Some((refusal_text(refusal), true)),
        SyncOutcome::Stopped => None,
    }
}

/// The pop-up over the video when the panel is not open; it says why.
pub(crate) const fn popup_text(outcome: SyncOutcome) -> Option<&'static str> {
    match outcome {
        SyncOutcome::Moved(_) => Some("Subtitles synced"),
        SyncOutcome::InTime => Some("The subtitles are in time already"),
        SyncOutcome::Refused(_) => Some("Subtitles not synced"),
        SyncOutcome::Stopped => None,
    }
}

const fn refusal_text(refusal: SyncRefusal) -> &'static str {
    match refusal {
        SyncRefusal::NoLines => "Nothing changed: this subtitle has no spoken lines.",
        SyncRefusal::NoSound => {
            "Nothing changed: the sound is not loaded yet. Let it play a moment and try again."
        }
        SyncRefusal::NoSpeech | SyncRefusal::TooFewLines => {
            "Nothing changed: too little is said here. Try again where people talk."
        }
        SyncRefusal::DoesNotFit => {
            "Nothing changed: this subtitle does not seem to belong to this video. Choose another one."
        }
        SyncRefusal::Unsure => {
            "Nothing changed: no sure match was found. Match a line, or choose another subtitle."
        }
        SyncRefusal::Live => "Nothing changed: a live channel cannot be synced.",
        SyncRefusal::NotTaken => "Nothing changed: the player did not take the new timing.",
    }
}

#[cfg(test)]
mod tests {
    use player_api::SubtitleDelay;

    use super::*;

    const REFUSALS: [SyncRefusal; 8] = [
        SyncRefusal::NoLines,
        SyncRefusal::NoSound,
        SyncRefusal::NoSpeech,
        SyncRefusal::TooFewLines,
        SyncRefusal::DoesNotFit,
        SyncRefusal::Unsure,
        SyncRefusal::Live,
        SyncRefusal::NotTaken,
    ];

    #[test]
    fn every_refusal_says_first_that_nothing_changed() {
        for refusal in REFUSALS {
            let (text, is_refusal) = outcome_text(SyncOutcome::Refused(refusal)).expect("a text");
            assert!(is_refusal);
            assert!(text.starts_with("Nothing changed: "), "{text}");
            assert!(text.len() <= 100, "fits three rows of the panel: {text}");
        }
    }

    #[test]
    fn a_sync_that_worked_is_no_refusal_and_a_stopped_one_says_nothing() {
        let moved = SyncOutcome::Moved(SubtitleDelay::from_ms(1_200));
        assert_eq!(outcome_text(moved).map(|(_, refusal)| refusal), Some(false));
        assert_eq!(
            outcome_text(SyncOutcome::InTime).map(|(_, refusal)| refusal),
            Some(false)
        );
        assert_eq!(outcome_text(SyncOutcome::Stopped), None);
        assert_eq!(popup_text(SyncOutcome::Stopped), None);
    }
}
