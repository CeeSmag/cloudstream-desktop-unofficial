//! The words of the player's pop-ups: what the viewer just did, and why the picture waits.
//!
//! Ported from the old app (`feedbackText.ts`, `BufferingIndicator.tsx`).

use player_api::{PlaybackState, PlaybackStatus, PlayerNotice};

use crate::from_start_plan::StartPlan;
use crate::seek_bar::format_time;

/// The pop-up when a jump is refused on a source that can't skip ahead.
pub(crate) const CANT_SKIP_AHEAD_TEXT: &str = "Can't skip ahead — that part isn't loaded yet";

/// Who chose the source that starts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PickedBy {
    /// The open, which picks one that can't skip ahead only when no seekable one works.
    Open,
    /// The viewer in the Sources menu, or the fallback after a failure.
    Switch,
}

/// How the viewer is told that a source that can't skip ahead started.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum FromStartFeedback {
    /// The short pop-up in the middle of the picture.
    Popup(String),
    /// The longer notice that stays a few seconds, for losing the place.
    Notice(String),
}

/// What to tell the viewer when a source starts with `plan`; None for a seekable source.
pub(crate) fn from_start_feedback(
    plan: StartPlan,
    picked_by: PickedBy,
) -> Option<FromStartFeedback> {
    let only_these = "Only sources that can't skip ahead were found";
    let feedback = match (plan, picked_by) {
        (StartPlan::At(_), _) => return None,
        (StartPlan::FromStart, _) => FromStartFeedback::Popup(
            "Can't skip ahead — jumps only within what's loaded".to_owned(),
        ),
        (StartPlan::CatchUp(ms), PickedBy::Open) => {
            FromStartFeedback::Notice(format!("{only_these} — catching up to {}", format_time(ms)))
        }
        (StartPlan::CatchUp(ms), PickedBy::Switch) => FromStartFeedback::Popup(format!(
            "Can't skip ahead — catching up to {}",
            format_time(ms)
        )),
        (StartPlan::StartOver, PickedBy::Open) => {
            FromStartFeedback::Notice(format!("{only_these} — starting from the beginning"))
        }
        (StartPlan::StartOver, PickedBy::Switch) => FromStartFeedback::Notice(
            "This source can't skip ahead — starting from the beginning".to_owned(),
        ),
    };
    Some(feedback)
}

/// Longest text a pop-up shows before it is cut with an ellipsis.
const MAX_POPUP_CHARS: usize = 60;

/// The pop-up's icon and words for something the viewer should know about the stream.
pub(crate) fn notice_feedback(notice: &PlayerNotice) -> (&'static str, String) {
    match notice {
        PlayerNotice::AudioFilesLeftOut { count: 1 } => {
            ("audio", "1 audio track could not be added".to_owned())
        }
        PlayerNotice::AudioFilesLeftOut { count } => {
            ("audio", format!("{count} audio tracks could not be added"))
        }
        PlayerNotice::NoSound => ("audio", flaw_text(FlawOnScreen::NoSound)),
        PlayerNotice::CannotKeepUp => {
            ("source", "This PC can't keep up with this video".to_owned())
        }
    }
}

/// What is wrong with the video that plays, as the viewer sees it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FlawOnScreen {
    NoSound,
    /// Another video than the title, `length_ms` long (0 when it was over at once).
    TooShort {
        length_ms: i64,
        is_episode: bool,
    },
    TooLong {
        length_ms: i64,
        is_episode: bool,
    },
}

/// What the viewer is told while the video goes on.
pub(crate) fn flaw_text(flaw: FlawOnScreen) -> String {
    let title = |is_episode| if is_episode { "episode" } else { "film" };
    match flaw {
        FlawOnScreen::NoSound => "This source has no sound".to_owned(),
        FlawOnScreen::TooShort {
            length_ms,
            is_episode,
        } if length_ms < 1_000 => {
            format!(
                "This video was over at once, so it is probably not this {}",
                title(is_episode)
            )
        }
        FlawOnScreen::TooShort {
            length_ms,
            is_episode,
        } => format!(
            "This video is only {} long, so it is probably not this {}",
            length_text(length_ms),
            title(is_episode)
        ),
        FlawOnScreen::TooLong {
            length_ms,
            is_episode: true,
        } => format!(
            "This file is {} long. It may hold several episodes",
            length_text(length_ms)
        ),
        FlawOnScreen::TooLong { length_ms, .. } => format!(
            "This file is {} long, so it may be more than this film",
            length_text(length_ms)
        ),
    }
}

/// What the viewer is told when the app goes on to another source.
pub(crate) fn left_flaw_text(flaw: FlawOnScreen) -> String {
    let what = match flaw {
        FlawOnScreen::NoSound => "That source had no sound".to_owned(),
        FlawOnScreen::TooShort { length_ms, .. } if length_ms < 1_000 => {
            "That video was over at once".to_owned()
        }
        FlawOnScreen::TooShort { length_ms, .. } => {
            format!("That video was only {} long", length_text(length_ms))
        }
        FlawOnScreen::TooLong { length_ms, .. } => {
            format!("That file was {} long", length_text(length_ms))
        }
    };
    format!("{what}, so another source plays now")
}

/// `22 seconds`, `12 minutes` or `6 h 20 min`.
fn length_text(length_ms: i64) -> String {
    let seconds = length_ms.max(0) / 1_000;
    let count = |number: i64, unit: &str| {
        let ending = if number == 1 { "" } else { "s" };
        format!("{number} {unit}{ending}")
    };
    match (seconds, seconds / 60) {
        (0..=119, _) => count(seconds, "second"),
        (_, minutes @ 0..=59) => count(minutes, "minute"),
        (_, minutes) => format!("{} h {} min", minutes / 60, minutes % 60),
    }
}

/// `+10 s` or `−10 s` for a jump forward or back.
pub(crate) fn seek_text(delta_ms: i64) -> String {
    let seconds = (delta_ms.unsigned_abs() + 500) / 1000;
    let sign = if delta_ms < 0 { '−' } else { '+' };
    format!("{sign}{seconds} s")
}

/// `Volume 55%`, or `Muted` at zero.
pub(crate) fn volume_text(percent: f32) -> String {
    if percent <= 0.0 {
        "Muted".to_owned()
    } else {
        format!("Volume {}%", percent.round())
    }
}

/// The pop-up for a chosen subtitle track; None when subtitles were switched off.
pub(crate) fn subtitle_text(label: Option<&str>) -> String {
    match label {
        Some(label) => shorten(&format!("Subtitles: {label}")),
        None => "Subtitles off".to_owned(),
    }
}

/// The pop-up for a chosen audio track.
pub(crate) fn audio_text(label: &str) -> String {
    shorten(&format!("Audio: {label}"))
}

/// The pop-up for a chosen stream source.
pub(crate) fn source_text(label: &str) -> String {
    shorten(&format!("Source: {label}"))
}

/// Cuts a text to the longest length a pop-up shows.
pub(crate) fn shorten(text: &str) -> String {
    if text.chars().count() <= MAX_POPUP_CHARS {
        return text.to_owned();
    }
    let kept: String = text.chars().take(MAX_POPUP_CHARS - 1).collect();
    format!("{kept}…")
}

/// What the top of the player says while the picture waits; empty when it does not.
pub(crate) fn waiting_text(status: &PlaybackStatus) -> String {
    match status.state {
        PlaybackState::Loading => "Loading stream…".to_owned(),
        PlaybackState::Failed(_) => String::new(),
        _ if status.is_buffering => match status.buffer_percent {
            Some(percent) if percent <= 100 => format!("Buffering {percent}%"),
            _ => "Buffering…".to_owned(),
        },
        _ => String::new(),
    }
}

/// True when a playing stream has sound but no picture.
pub(crate) fn audio_only(status: &PlaybackStatus) -> bool {
    !status.has_video && matches!(status.state, PlaybackState::Playing | PlaybackState::Paused)
}

/// Wheel distance (logical pixels; Slint makes one mouse-wheel notch 60) per percent of volume:
/// a notch is 5 %.
pub(crate) const WHEEL_PX_PER_PERCENT: f32 = 12.0;

/// Turns a wheel movement into a volume change in whole percent (up raises it). `carry` is the
/// part of earlier movements that did not make a whole percent yet, so the small steps of a
/// touchpad are not lost; the new carry comes back with the change (from the old wheelVolume.ts).
pub(crate) fn wheel_volume_delta(delta_y: f32, carry: f32) -> (f32, f32) {
    let total = carry + delta_y;
    let delta = (total / WHEEL_PX_PER_PERCENT).trunc();
    (delta, total - delta * WHEEL_PX_PER_PERCENT)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn from_start_feedback_says_nothing_for_a_seekable_source() {
        assert_eq!(
            from_start_feedback(StartPlan::At(489_200), PickedBy::Open),
            None
        );
    }

    #[test]
    fn from_start_feedback_tells_the_open_found_only_such_sources() {
        assert_eq!(
            from_start_feedback(StartPlan::StartOver, PickedBy::Open),
            Some(FromStartFeedback::Notice(
                "Only sources that can't skip ahead were found — starting from the beginning"
                    .to_owned()
            ))
        );
        let catch_up = from_start_feedback(StartPlan::CatchUp(200_000), PickedBy::Open);
        assert!(
            matches!(catch_up, Some(FromStartFeedback::Notice(text)) if text.ends_with("catching up to 3:20"))
        );
    }

    #[test]
    fn from_start_feedback_after_a_switch_fits_the_pop_up_or_stays_as_a_notice() {
        let catch_up = from_start_feedback(StartPlan::CatchUp(200_000), PickedBy::Switch);
        assert_eq!(
            catch_up,
            Some(FromStartFeedback::Popup(
                "Can't skip ahead — catching up to 3:20".to_owned()
            ))
        );
        for plan in [StartPlan::CatchUp(4_000_000), StartPlan::FromStart] {
            if let Some(FromStartFeedback::Popup(text)) =
                from_start_feedback(plan, PickedBy::Switch)
            {
                assert!(text.chars().count() <= MAX_POPUP_CHARS, "{text}");
            }
        }
        assert!(CANT_SKIP_AHEAD_TEXT.chars().count() <= MAX_POPUP_CHARS);
        assert!(matches!(
            from_start_feedback(StartPlan::StartOver, PickedBy::Switch),
            Some(FromStartFeedback::Notice(_))
        ));
    }

    #[test]
    fn notice_feedback_says_how_many_audio_tracks_are_missing() {
        let one = PlayerNotice::AudioFilesLeftOut { count: 1 };
        let three = PlayerNotice::AudioFilesLeftOut { count: 3 };
        assert_eq!(
            notice_feedback(&one),
            ("audio", "1 audio track could not be added".to_owned())
        );
        assert_eq!(
            notice_feedback(&three).1,
            "3 audio tracks could not be added"
        );
        assert!(notice_feedback(&three).1.chars().count() <= MAX_POPUP_CHARS);
    }

    #[test]
    fn flaw_text_says_plainly_what_is_wrong_with_the_video() {
        let short = |length_ms, is_episode| FlawOnScreen::TooShort {
            length_ms,
            is_episode,
        };
        let long = |length_ms, is_episode| FlawOnScreen::TooLong {
            length_ms,
            is_episode,
        };
        let cases = [
            (FlawOnScreen::NoSound, "This source has no sound"),
            (
                short(22_400, false),
                "This video is only 22 seconds long, so it is probably not this film",
            ),
            (
                short(600_000, true),
                "This video is only 10 minutes long, so it is probably not this episode",
            ),
            (
                short(0, true),
                "This video was over at once, so it is probably not this episode",
            ),
            (
                long(22_800_000, true),
                "This file is 6 h 20 min long. It may hold several episodes",
            ),
            (
                long(22_800_000, false),
                "This file is 6 h 20 min long, so it may be more than this film",
            ),
        ];
        for (flaw, expected) in cases {
            assert_eq!(flaw_text(flaw), expected);
        }
    }

    #[test]
    fn left_flaw_text_says_why_another_source_plays() {
        let short = |length_ms| FlawOnScreen::TooShort {
            length_ms,
            is_episode: false,
        };
        let long = FlawOnScreen::TooLong {
            length_ms: 22_800_000,
            is_episode: true,
        };
        let cases = [
            (FlawOnScreen::NoSound, "That source had no sound"),
            (short(22_000), "That video was only 22 seconds long"),
            (short(1), "That video was over at once"),
            (long, "That file was 6 h 20 min long"),
        ];
        for (flaw, why) in cases {
            let expected = format!("{why}, so another source plays now");
            assert_eq!(left_flaw_text(flaw), expected);
        }
    }

    #[test]
    fn length_text_uses_the_unit_a_viewer_would() {
        let cases = [
            (1_000, "1 second"),
            (119_999, "119 seconds"),
            (120_000, "2 minutes"),
            (3_599_000, "59 minutes"),
            (3_600_000, "1 h 0 min"),
        ];
        for (length_ms, expected) in cases {
            assert_eq!(length_text(length_ms), expected);
        }
    }

    #[test]
    fn wheel_volume_delta_notches_and_touchpad_steps() {
        assert_eq!(
            wheel_volume_delta(60.0, 0.0),
            (5.0, 0.0),
            "one notch up is 5 %"
        );
        assert_eq!(wheel_volume_delta(-120.0, 0.0), (-10.0, 0.0));
        let (first, carry) = wheel_volume_delta(7.0, 0.0);
        assert_eq!(first, 0.0, "a small touchpad step waits");
        let (second, carry) = wheel_volume_delta(7.0, carry);
        assert_eq!(second, 1.0, "until steps add up to a percent");
        assert!((carry - 2.0).abs() < 1e-6);
    }

    #[test]
    fn seek_text_signs_and_rounds() {
        assert_eq!(seek_text(10_000), "+10 s");
        assert_eq!(seek_text(-10_000), "−10 s");
        assert_eq!(seek_text(4_600), "+5 s");
    }

    #[test]
    fn volume_text_says_muted_at_zero() {
        assert_eq!(volume_text(0.0), "Muted");
        assert_eq!(volume_text(54.6), "Volume 55%");
    }

    #[test]
    fn track_texts_and_long_labels_are_cut() {
        assert_eq!(subtitle_text(None), "Subtitles off");
        assert_eq!(subtitle_text(Some("English")), "Subtitles: English");
        assert_eq!(audio_text("Japanese"), "Audio: Japanese");
        let long = source_text(&"x".repeat(100));
        assert_eq!(long.chars().count(), MAX_POPUP_CHARS);
        assert!(long.ends_with('…'));
    }

    #[test]
    fn waiting_text_loading_buffering_with_and_without_percent() {
        let mut status = PlaybackStatus {
            state: PlaybackState::Loading,
            ..PlaybackStatus::default()
        };
        assert_eq!(waiting_text(&status), "Loading stream…");
        status.state = PlaybackState::Playing;
        assert_eq!(waiting_text(&status), "");
        status.is_buffering = true;
        assert_eq!(waiting_text(&status), "Buffering…");
        status.buffer_percent = Some(45);
        assert_eq!(waiting_text(&status), "Buffering 45%");
        status.state = PlaybackState::Failed("x".into());
        assert_eq!(
            waiting_text(&status),
            "",
            "a failed stream shows its error instead"
        );
    }

    #[test]
    fn audio_only_needs_a_playing_stream_without_picture() {
        let mut status = PlaybackStatus {
            state: PlaybackState::Playing,
            ..PlaybackStatus::default()
        };
        assert!(audio_only(&status));
        status.has_video = true;
        assert!(!audio_only(&status));
        status.has_video = false;
        status.state = PlaybackState::Loading;
        assert!(!audio_only(&status));
    }
}
