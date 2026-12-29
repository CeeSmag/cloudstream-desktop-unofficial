//! Pure state machine deciding which Cloudflare check the viewer is told about.
//!
//! One site at a time is shown while the others wait behind it (`+N more`). The check on the card
//! always comes first: it is what the viewer looks at. Then `NeedsPermission` > `NeedsInput` >
//! `Failed` > `Verifying` > `Verified`. A check that runs out of sight (`Starting`) is not shown at
//! all: most pass by themselves.
//!
//! Key invariants:
//! - A terminal `Verified` confirmation carries a mandatory expiry deadline and **never** blocks
//!   any active waiting prompt (`NeedsPermission`, `Failed`, or `Verifying`).
//! - A running `Verifying` check yields to an incoming `NeedsPermission` prompt and returns to the
//!   queue preserving its original arrival order.
//! - A newer active check or successful verification for a host clears any stale `Failed` prompt
//!   for that same host.

use std::time::Instant;

use cloudflare_bridge::CloudflareEvent;

pub(crate) use crate::prompt_phase::{PromptPhase, CARD_LINGERS, VERIFIED_SHOWN};

/// One site's verification prompt tracked by [`PromptQueue`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CloudflarePrompt {
    pub(crate) request_id: String,
    pub(crate) host: String,
    pub(crate) phase: PromptPhase,
}

/// Coarse display state projected to the Slint banner.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum BannerPhase {
    Hidden,
    OnCard,
    NeedsPermission,
    NeedsInput,
    Verifying,
    Verified,
    Failed,
}

/// Immutable projection of [`PromptQueue`] rendered into `CloudflareBannerState`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct BannerSnapshot {
    pub(crate) phase: BannerPhase,
    pub(crate) host: String,
    pub(crate) message: String,
    pub(crate) can_retry: bool,
    /// The check on the card did not pass by itself.
    pub(crate) needs_input: bool,
    pub(crate) waiting_count: usize,
    pub(crate) can_cycle: bool,
}

impl BannerSnapshot {
    fn hidden() -> Self {
        Self {
            phase: BannerPhase::Hidden,
            host: String::new(),
            message: String::new(),
            can_retry: false,
            needs_input: false,
            waiting_count: 0,
            can_cycle: false,
        }
    }
}

/// Action sent to `cloudflare_bridge::WatchHandle` in response to a viewer click.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum BannerCommand {
    Verify { id: String },
    Show { id: String },
    Retry { id: String },
    Dismiss { id: String },
}

/// Side-effect summary returned by [`PromptQueue::apply_event`].
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub(crate) struct ApplyOutcome {
    /// Host just approved by the viewer, to be persisted in settings.
    pub(crate) granted_host: Option<String>,
    /// True when a verification check passed.
    pub(crate) passed: bool,
    /// True when it passed after its search was over.
    pub(crate) passed_late: bool,
    /// True when the visible banner snapshot changed and needs re-rendering.
    pub(crate) changed: bool,
}

impl ApplyOutcome {
    fn granted(host: String) -> Self {
        Self {
            granted_host: Some(host),
            passed: false,
            passed_late: false,
            changed: false,
        }
    }
}

struct QueuedPrompt {
    prompt: CloudflarePrompt,
    order: u64,
}

/// The prompt currently displayed on the banner and the prompts waiting behind it.
#[derive(Default)]
pub(crate) struct PromptQueue {
    shown: Option<QueuedPrompt>,
    waiting: Vec<QueuedPrompt>,
    next_order: u64,
}

impl PromptQueue {
    /// Current immutable view-model for rendering the banner.
    pub(crate) fn snapshot(&self) -> BannerSnapshot {
        let shown = self
            .shown
            .as_ref()
            .filter(|shown| shown.prompt.phase != PromptPhase::Starting);
        let Some(shown) = shown else {
            return BannerSnapshot::hidden();
        };
        let (phase, message, can_retry) = match &shown.prompt.phase {
            PromptPhase::OnCard { .. } | PromptPhase::BetweenPages { .. } => {
                (BannerPhase::OnCard, String::new(), false)
            }
            PromptPhase::Starting => (BannerPhase::Hidden, String::new(), false),
            PromptPhase::NeedsPermission => (BannerPhase::NeedsPermission, String::new(), false),
            PromptPhase::NeedsInput => (BannerPhase::NeedsInput, String::new(), false),
            PromptPhase::Verifying => (BannerPhase::Verifying, String::new(), false),
            PromptPhase::Verified { .. } => (BannerPhase::Verified, String::new(), false),
            PromptPhase::Failed { reason, can_retry } => {
                (BannerPhase::Failed, reason.clone(), *can_retry)
            }
        };
        let priority = shown.prompt.phase.priority();
        let can_cycle = shown.prompt.phase.is_active()
            && self
                .waiting
                .iter()
                .any(|entry| entry.prompt.phase.priority() == priority);
        BannerSnapshot {
            phase,
            host: shown.prompt.host.clone(),
            message,
            can_retry,
            needs_input: shown.prompt.phase == PromptPhase::OnCard { needs_input: true },
            waiting_count: self.waiting_behind(),
            can_cycle,
        }
    }

    /// How many sites the viewer sees announced behind the shown one. Checks that run out of
    /// sight do not count: most pass by themselves.
    fn waiting_behind(&self) -> usize {
        self.waiting
            .iter()
            .filter(|entry| entry.prompt.phase != PromptPhase::Starting)
            .count()
    }

    fn is_shown(&self, id: &str) -> bool {
        self.shown
            .as_ref()
            .is_some_and(|shown| shown.prompt.request_id == id)
    }

    fn phase_of(&self, id: &str) -> Option<&PromptPhase> {
        self.shown
            .iter()
            .chain(&self.waiting)
            .find(|entry| entry.prompt.request_id == id)
            .map(|entry| &entry.prompt.phase)
    }

    fn all_phases(&self) -> impl Iterator<Item = &PromptPhase> {
        self.shown
            .iter()
            .chain(&self.waiting)
            .map(|entry| &entry.prompt.phase)
    }

    /// How many sites cannot go on without the viewer.
    pub(crate) fn needing_viewer(&self) -> usize {
        self.all_phases()
            .filter(|phase| {
                matches!(
                    phase,
                    PromptPhase::OnCard { .. }
                        | PromptPhase::BetweenPages { .. }
                        | PromptPhase::NeedsPermission
                        | PromptPhase::NeedsInput
                )
            })
            .count()
    }

    /// The checks that wait for the viewer's go-ahead.
    pub(crate) fn awaiting_permission(&self) -> Vec<String> {
        self.shown
            .iter()
            .chain(&self.waiting)
            .filter(|entry| entry.prompt.phase == PromptPhase::NeedsPermission)
            .map(|entry| entry.prompt.request_id.clone())
            .collect()
    }

    /// True while a check the viewer asked for has not come to its page yet.
    pub(crate) fn is_viewers_check_starting(&self) -> bool {
        self.all_phases()
            .any(|phase| *phase == PromptPhase::Verifying)
    }

    /// Drops every failed check, as if the viewer had dismissed it, and returns their requests.
    /// This is for a video: failures say nothing about it, and are old news once it is over.
    pub(crate) fn forget_failures(&mut self) -> Vec<String> {
        let has_failed =
            |entry: &mut QueuedPrompt| matches!(entry.prompt.phase, PromptPhase::Failed { .. });
        let shown = self.shown.take_if(has_failed);
        let waiting = self.waiting.extract_if(.., has_failed);
        let forgotten = shown.into_iter().chain(waiting);
        let forgotten = forgotten.map(|entry| entry.prompt.request_id).collect();
        self.reconcile();
        forgotten
    }

    /// True while a check may still pass.
    pub(crate) fn is_checking(&self) -> bool {
        self.all_phases().any(|phase| {
            !matches!(
                phase,
                PromptPhase::Failed { .. } | PromptPhase::Verified { .. }
            )
        })
    }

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

    /// Applies one watcher event at `now` and reconciles what should be on screen.
    pub(crate) fn apply_event(&mut self, event: CloudflareEvent, now: Instant) -> ApplyOutcome {
        let before = self.snapshot();
        let (mut passed, mut passed_late) = (false, false);
        match event {
            CloudflareEvent::PermissionGranted { host } => return ApplyOutcome::granted(host),
            CloudflareEvent::NeedsPermission { host, id } => {
                self.raise_fresh(id, host, PromptPhase::NeedsPermission);
            }
            CloudflareEvent::Verifying { host, id } => {
                let phase = self.phase_when_checking(&id);
                self.raise_fresh(id, host, phase);
            }
            CloudflareEvent::Checking { host, id } => {
                let phase = self.phase_out_of_sight(&id, now);
                self.raise_fresh(id, host, phase);
            }
            CloudflareEvent::Shown { host, id } => {
                let needs_input = matches!(
                    self.phase_of(&id),
                    Some(PromptPhase::NeedsInput | PromptPhase::OnCard { needs_input: true })
                );
                self.take_card_from_others(&id);
                self.raise_fresh(id, host, PromptPhase::OnCard { needs_input });
            }
            CloudflareEvent::NeedsInput { host, id } => {
                let phase = match self.phase_of(&id) {
                    Some(PromptPhase::OnCard { .. } | PromptPhase::BetweenPages { .. }) => {
                        PromptPhase::OnCard { needs_input: true }
                    }
                    _ => PromptPhase::NeedsInput,
                };
                self.raise_fresh(id, host, phase);
            }
            CloudflareEvent::Failed {
                host,
                id,
                reason,
                retry,
            } => self.raise_phase(
                id,
                host,
                PromptPhase::Failed {
                    reason,
                    can_retry: retry,
                },
            ),
            CloudflareEvent::Passed { host, id, too_late } => {
                passed = true;
                passed_late = too_late;
                self.clear_failed_for_host(&host, &id);
                self.settle_passed(host, id, now);
            }
            CloudflareEvent::Dismissed { id } => self.remove_id(&id),
            // Silent WebViewResolver runtime failure is handled by webview_dialog, not the banner.
            CloudflareEvent::ResolveRuntimeMissing { .. } => {}
        }
        self.reconcile();
        ApplyOutcome {
            granted_host: None,
            passed,
            passed_late,
            changed: before != self.snapshot(),
        }
    }

    /// Ends a shown `Verified` confirmation, or a card without a page, whose time is over at `now`.
    pub(crate) fn expire(&mut self, now: Instant) -> bool {
        let Some(shown) = self.shown.as_mut() else {
            return false;
        };
        match shown.prompt.phase {
            PromptPhase::Verified { until } if now >= until => self.shown = None,
            PromptPhase::BetweenPages { until } if now >= until => {
                shown.prompt.phase = PromptPhase::Starting;
            }
            _ => return false,
        }
        self.reconcile();
        true
    }

    /// Command for the banner's primary button (`Verify`, `Open verification`, or `Try again`).
    pub(crate) fn primary_action(&self) -> Option<BannerCommand> {
        let shown = &self.shown.as_ref()?.prompt;
        match shown.phase {
            PromptPhase::NeedsPermission => Some(BannerCommand::Verify {
                id: shown.request_id.clone(),
            }),
            PromptPhase::OnCard { .. } | PromptPhase::Verifying | PromptPhase::NeedsInput => {
                Some(BannerCommand::Show {
                    id: shown.request_id.clone(),
                })
            }
            PromptPhase::Failed {
                can_retry: true, ..
            } => Some(BannerCommand::Retry {
                id: shown.request_id.clone(),
            }),
            PromptPhase::Failed {
                can_retry: false, ..
            }
            | PromptPhase::Verified { .. }
            | PromptPhase::BetweenPages { .. }
            | PromptPhase::Starting => None,
        }
    }

    /// Transitions the shown retryable `Failed` prompt into `Verifying` under `new_id`.
    pub(crate) fn begin_retry(&mut self, failed_id: &str, new_id: String) -> bool {
        let Some(shown) = self.shown.as_mut() else {
            return false;
        };
        let retryable = shown.prompt.request_id == failed_id
            && matches!(
                shown.prompt.phase,
                PromptPhase::Failed {
                    can_retry: true,
                    ..
                }
            );
        if !retryable {
            return false;
        }
        shown.prompt.request_id = new_id;
        shown.prompt.phase = PromptPhase::Verifying;
        self.reconcile();
        true
    }

    /// Dismisses the shown prompt, advances the queue, and returns a watcher command if active.
    pub(crate) fn dismiss_shown(&mut self) -> Option<BannerCommand> {
        let dismissed = self.shown.take()?;
        self.reconcile();
        dismissed
            .prompt
            .phase
            .is_active()
            .then_some(BannerCommand::Dismiss {
                id: dismissed.prompt.request_id,
            })
    }

    /// Rotates the shown active prompt to the back of waiting prompts in the same priority tier.
    pub(crate) fn cycle_next(&mut self) -> bool {
        let Some(mut previous) = self.shown.take() else {
            return false;
        };
        let next_idx = previous
            .prompt
            .phase
            .is_active()
            .then(|| self.oldest_waiting_with_priority(previous.prompt.phase.priority()))
            .flatten();
        let Some(next_idx) = next_idx else {
            self.shown = Some(previous);
            return false;
        };
        let next = self.waiting.remove(next_idx);
        previous.order = self.take_order();
        self.waiting.push(previous);
        self.shown = Some(next);
        true
    }

    fn oldest_waiting_with_priority(&self, priority: u8) -> Option<usize> {
        self.waiting
            .iter()
            .enumerate()
            .filter(|(_, entry)| entry.prompt.phase.priority() == priority)
            .min_by_key(|(_, entry)| entry.order)
            .map(|(index, _)| index)
    }

    /// A check the viewer started stays on show; one that began by itself is not announced.
    fn phase_when_checking(&self, id: &str) -> PromptPhase {
        match self.phase_of(id) {
            Some(PromptPhase::NeedsPermission | PromptPhase::Verifying) => PromptPhase::Verifying,
            Some(known @ (PromptPhase::OnCard { .. } | PromptPhase::NeedsInput)) => known.clone(),
            _ => PromptPhase::Starting,
        }
    }

    /// The check needs nobody now: it only began, or its page went after a tick.
    fn phase_out_of_sight(&self, id: &str, now: Instant) -> PromptPhase {
        match self.phase_of(id) {
            Some(known @ (PromptPhase::Verifying | PromptPhase::BetweenPages { .. })) => {
                known.clone()
            }
            Some(PromptPhase::OnCard { .. }) if self.is_shown(id) => PromptPhase::BetweenPages {
                until: now + CARD_LINGERS,
            },
            _ => PromptPhase::Starting,
        }
    }

    /// The card is with the check `id` now: the viewer asked for it while another was there.
    fn take_card_from_others(&mut self, id: &str) {
        for entry in self.shown.iter_mut().chain(&mut self.waiting) {
            if let PromptPhase::OnCard { needs_input } = entry.prompt.phase {
                if entry.prompt.request_id != id {
                    entry.prompt.phase = if needs_input {
                        PromptPhase::NeedsInput
                    } else {
                        PromptPhase::Starting
                    };
                }
            }
        }
    }

    fn raise_fresh(&mut self, request_id: String, host: String, phase: PromptPhase) {
        self.clear_failed_for_host(&host, &request_id);
        self.raise(CloudflarePrompt {
            request_id,
            host,
            phase,
        });
    }

    fn raise_phase(&mut self, request_id: String, host: String, phase: PromptPhase) {
        self.raise(CloudflarePrompt {
            request_id,
            host,
            phase,
        });
    }

    fn take_order(&mut self) -> u64 {
        self.next_order += 1;
        self.next_order
    }

    fn clear_failed_for_host(&mut self, host: &str, keep_id: &str) {
        let is_stale_failure = |prompt: &CloudflarePrompt| {
            prompt.request_id != keep_id
                && prompt.host.eq_ignore_ascii_case(host)
                && matches!(prompt.phase, PromptPhase::Failed { .. })
        };
        if self
            .shown
            .as_ref()
            .is_some_and(|shown| is_stale_failure(&shown.prompt))
        {
            self.shown = None;
        }
        self.waiting
            .retain(|entry| !is_stale_failure(&entry.prompt));
    }

    fn settle_passed(&mut self, host: String, id: String, now: Instant) {
        if matches!(
            self.phase_of(&id),
            Some(PromptPhase::Starting | PromptPhase::BetweenPages { .. })
        ) {
            // Nobody was told that it began, or the closing card says enough.
            self.remove_id(&id);
        } else if let Some(shown) = self
            .shown
            .as_mut()
            .filter(|shown| shown.prompt.request_id == id)
        {
            shown.prompt.host = host;
            shown.prompt.phase = PromptPhase::Verified {
                until: now + VERIFIED_SHOWN,
            };
        } else {
            self.waiting.retain(|entry| entry.prompt.request_id != id);
        }
    }

    fn remove_id(&mut self, id: &str) {
        if self
            .shown
            .as_ref()
            .is_some_and(|shown| shown.prompt.request_id == id)
        {
            self.shown = None;
        } else {
            self.waiting.retain(|entry| entry.prompt.request_id != id);
        }
    }

    fn raise(&mut self, prompt: CloudflarePrompt) {
        if let Some(shown) = self
            .shown
            .as_mut()
            .filter(|shown| shown.prompt.request_id == prompt.request_id)
        {
            shown.prompt = prompt;
        } else if let Some(entry) = self
            .waiting
            .iter_mut()
            .find(|entry| entry.prompt.request_id == prompt.request_id)
        {
            entry.prompt = prompt;
        } else {
            let order = self.take_order();
            self.waiting.push(QueuedPrompt { prompt, order });
        }
    }

    fn best_waiting(&self) -> Option<(usize, &PromptPhase)> {
        self.waiting
            .iter()
            .enumerate()
            .min_by_key(|(_, entry)| (entry.prompt.phase.priority(), entry.order))
            .map(|(index, entry)| (index, &entry.prompt.phase))
    }

    fn reconcile(&mut self) {
        let Some((best_idx, best_phase)) = self.best_waiting() else {
            return;
        };
        if self
            .shown
            .as_ref()
            .is_some_and(|shown| !shown.prompt.phase.yields_to(best_phase))
        {
            return;
        }
        let next = self.waiting.remove(best_idx);
        if let Some(mut previous) = self.shown.replace(next) {
            if matches!(previous.prompt.phase, PromptPhase::BetweenPages { .. }) {
                previous.prompt.phase = PromptPhase::Starting;
            }
            if previous.prompt.phase.is_active() {
                self.waiting.push(previous);
            }
        }
    }
}

#[cfg(test)]
#[path = "cloudflare_prompts_tests.rs"]
mod tests;
