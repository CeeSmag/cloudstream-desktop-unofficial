//! What the [`PromptQueue`] knows of the check on the card.

use super::{BannerCommand, PromptPhase, PromptQueue};

impl PromptQueue {
    /// The card closed: its check waits for the viewer until the card is back.
    pub(crate) fn card_closed(&mut self) -> bool {
        let before = self.snapshot();
        for entry in self.shown.iter_mut().chain(&mut self.waiting) {
            match entry.prompt.phase {
                PromptPhase::OnCard { .. } => entry.prompt.phase = PromptPhase::NeedsInput,
                PromptPhase::BetweenPages { .. } => entry.prompt.phase = PromptPhase::Starting,
                _ => {}
            }
        }
        self.reconcile();
        before != self.snapshot()
    }

    /// Notes whether nothing happens in the page of `id`. It is only told of a page on the card.
    pub(super) fn note_standstill(&mut self, id: &str, is_still: bool) {
        for entry in self.shown.iter_mut().chain(&mut self.waiting) {
            if entry.prompt.request_id == id {
                if let PromptPhase::OnCard { stands_still } = &mut entry.prompt.phase {
                    *stands_still = is_still;
                }
            }
        }
    }

    /// The viewer took up the offer to load the page on the card again, which ends it.
    pub(crate) fn load_again(&mut self) -> Option<BannerCommand> {
        let shown = &mut self.shown.as_mut()?.prompt;
        let PromptPhase::OnCard { stands_still } = &mut shown.phase else {
            return None;
        };
        std::mem::take(stands_still).then(|| BannerCommand::LoadAgain {
            id: shown.request_id.clone(),
        })
    }

    /// The card is with the check `id` now: the viewer asked for it while another was there.
    pub(super) fn take_card_from_others(&mut self, id: &str) {
        for entry in self.shown.iter_mut().chain(&mut self.waiting) {
            let is_other = entry.prompt.request_id != id;
            if is_other && matches!(entry.prompt.phase, PromptPhase::OnCard { .. }) {
                entry.prompt.phase = PromptPhase::NeedsInput;
            }
        }
    }
}
