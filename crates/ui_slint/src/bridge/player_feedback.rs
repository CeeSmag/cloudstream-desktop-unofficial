//! The pop-up in the middle of the player that confirms what the viewer just did.

use player_api::PlayerNotice;

use crate::feedback_text::{from_start_feedback, notice_feedback, FromStartFeedback, PickedBy};
use crate::from_start_plan::StartPlan;
use crate::CloudStream;

use super::bridge_context::BridgeContext;
use super::smoother_switch::offer_smoother_source;

/// Shows `text` with `icon` (and a level bar from 0 to 1 when given); a newer one replaces it.
pub(crate) fn show_feedback(ui: &CloudStream, icon: &str, text: String, level: Option<f32>) {
    ui.set_player_feedback_icon(icon.into());
    ui.set_player_feedback(text.into());
    ui.set_player_feedback_level(level.map_or(-1.0, |level| level.clamp(0.0, 1.0)));
    ui.set_player_feedback_count(ui.get_player_feedback_count().wrapping_add(1));
}

/// Tells the viewer that a source that can't skip ahead started with `plan` (nothing for a seekable
/// one): the pop-up for a short note, the longer notice when the place is lost. Returns whether the
/// pop-up was used.
pub(crate) fn show_from_start_feedback(
    ui: &CloudStream,
    plan: StartPlan,
    picked_by: PickedBy,
) -> bool {
    let Some(feedback) = from_start_feedback(plan, picked_by) else {
        return false;
    };
    tracing::info!(?plan, ?picked_by, "a source that can't skip ahead started");
    match feedback {
        FromStartFeedback::Popup(text) => {
            show_feedback(ui, "source", text, None);
            true
        }
        FromStartFeedback::Notice(text) => {
            ui.set_notice(text.into());
            false
        }
    }
}

/// Shows what the viewer should know about the stream (for example audio tracks left out), each
/// notice once; the newest replaces an older one still on screen.
pub(crate) fn show_notices(ctx: &BridgeContext, ui: &CloudStream, notices: &[PlayerNotice]) {
    for notice in notices {
        match notice {
            PlayerNotice::CannotKeepUp => {
                offer_smoother_source(ctx, ui);
                continue;
            }
            // `source_flaws` goes on to a source with sound, or tells.
            PlayerNotice::NoSound => continue,
            PlayerNotice::AudioFilesLeftOut { .. } => {}
        }
        let (icon, text) = notice_feedback(notice);
        tracing::info!(?notice, "telling the viewer about the stream");
        show_feedback(ui, icon, text, None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bridge::test_bridge::TestBridge;

    #[test]
    fn a_notice_reaches_the_pop_up_once_and_no_notice_changes_nothing() {
        let bridge = TestBridge::new("player-notice");
        let before = bridge.ui.get_player_feedback_count();
        show_notices(&bridge.ctx, &bridge.ui, &[]);
        assert_eq!(bridge.ui.get_player_feedback_count(), before);
        let left_out = PlayerNotice::AudioFilesLeftOut { count: 2 };
        show_notices(&bridge.ctx, &bridge.ui, &[left_out]);
        assert_eq!(
            bridge.ui.get_player_feedback_count(),
            before.wrapping_add(1)
        );
        assert_eq!(
            bridge.ui.get_player_feedback().as_str(),
            "2 audio tracks could not be added"
        );
        assert_eq!(bridge.ui.get_player_feedback_icon().as_str(), "audio");
    }
}
