use std::time::{Duration, Instant};

use cloudflare_bridge::CloudflareEvent;

use super::*;

fn t0() -> Instant {
    Instant::now()
}

fn needs_permission(host: &str, id: &str) -> CloudflareEvent {
    CloudflareEvent::NeedsPermission {
        host: host.to_owned(),
        id: id.to_owned(),
    }
}

fn verifying(host: &str, id: &str) -> CloudflareEvent {
    CloudflareEvent::Verifying {
        host: host.to_owned(),
        id: id.to_owned(),
    }
}

fn passed(host: &str, id: &str) -> CloudflareEvent {
    CloudflareEvent::Passed {
        host: host.to_owned(),
        id: id.to_owned(),
        too_late: false,
    }
}

fn checking(host: &str, id: &str) -> CloudflareEvent {
    CloudflareEvent::Checking {
        host: host.to_owned(),
        id: id.to_owned(),
    }
}

fn shown_on_card(host: &str, id: &str) -> CloudflareEvent {
    CloudflareEvent::Shown {
        host: host.to_owned(),
        id: id.to_owned(),
    }
}

fn needs_input(host: &str, id: &str) -> CloudflareEvent {
    CloudflareEvent::NeedsInput {
        host: host.to_owned(),
        id: id.to_owned(),
    }
}

/// A check the viewer started themself, which is announced while it runs.
fn start_check(queue: &mut PromptQueue, host: &str, id: &str) -> ApplyOutcome {
    let before = queue.snapshot();
    queue.raise_fresh(id.to_owned(), host.to_owned(), PromptPhase::Verifying);
    queue.reconcile();
    ApplyOutcome {
        changed: before != queue.snapshot(),
        ..ApplyOutcome::default()
    }
}

fn failed(host: &str, id: &str, reason: &str, retry: bool) -> CloudflareEvent {
    CloudflareEvent::Failed {
        host: host.to_owned(),
        id: id.to_owned(),
        reason: reason.to_owned(),
        retry,
    }
}

fn dismissed(id: &str) -> CloudflareEvent {
    CloudflareEvent::Dismissed { id: id.to_owned() }
}

fn shown_id(queue: &PromptQueue) -> Option<&str> {
    queue
        .shown
        .as_ref()
        .map(|entry| entry.prompt.request_id.as_str())
}

#[test]
fn empty_queue_projects_hidden_snapshot_and_no_actions() {
    let mut queue = PromptQueue::default();
    assert_eq!(
        queue.snapshot(),
        BannerSnapshot {
            phase: BannerPhase::Hidden,
            host: String::new(),
            message: String::new(),
            can_retry: false,
            needs_input: false,
            can_load_again: false,
            waiting_count: 0,
            can_cycle: false,
        }
    );
    assert_eq!(queue.primary_action(), None);
    assert_eq!(queue.dismiss_shown(), None);
    assert!(!queue.cycle_next());
    assert!(!queue.begin_retry("r1", "retry-1".into()));
    assert!(!queue.expire(t0()));
}

#[test]
fn permission_granted_reports_host_without_mutating_banner() {
    let mut queue = PromptQueue::default();
    let now = t0();
    let outcome = queue.apply_event(
        CloudflareEvent::PermissionGranted {
            host: "films.test".into(),
        },
        now,
    );
    assert_eq!(
        outcome,
        ApplyOutcome {
            granted_host: Some("films.test".into()),
            passed: false,
            passed_late: false,
            changed: false,
        }
    );
    assert_eq!(queue.snapshot().phase, BannerPhase::Hidden);
}

#[test]
fn first_prompt_is_shown_and_others_wait_in_arrival_order() {
    let mut queue = PromptQueue::default();
    let now = t0();
    let first = queue.apply_event(needs_permission("a.test", "a"), now);
    let second = queue.apply_event(needs_permission("b.test", "b"), now);
    let third = queue.apply_event(needs_permission("c.test", "c"), now);
    assert_eq!(
        (first.changed, second.changed, third.changed),
        (true, true, true)
    );
    assert_eq!(shown_id(&queue), Some("a"));
    assert_eq!(queue.snapshot().waiting_count, 2);
    assert!(queue.snapshot().can_cycle);
}

#[test]
fn dismissing_advances_queued_prompts_in_arrival_order() {
    let mut queue = PromptQueue::default();
    let now = t0();
    for (host, id) in [("a.test", "a"), ("b.test", "b"), ("c.test", "c")] {
        queue.apply_event(needs_permission(host, id), now);
    }
    assert_eq!(
        queue.dismiss_shown(),
        Some(BannerCommand::Dismiss { id: "a".into() })
    );
    assert_eq!(shown_id(&queue), Some("b"));
    assert!(queue.apply_event(dismissed("b"), now).changed);
    assert_eq!(shown_id(&queue), Some("c"));
    assert_eq!(
        (queue.snapshot().waiting_count, queue.snapshot().can_cycle),
        (0, false)
    );
}

#[test]
fn in_place_update_changes_shown_or_waiting_entry_without_duplicating() {
    let mut queue = PromptQueue::default();
    let now = t0();
    queue.apply_event(needs_permission("a.test", "a"), now);
    start_check(&mut queue, "b.test", "b");
    let outcome = queue.apply_event(failed("b.test", "b", "timeout", true), now);
    assert!(
        !outcome.changed,
        "hidden waiting update leaves banner unchanged"
    );
    assert_eq!(queue.snapshot().waiting_count, 1);

    let update = start_check(&mut queue, "a.test", "a");
    assert!(update.changed);
    assert_eq!(queue.snapshot().phase, BannerPhase::Verifying);
    assert_eq!(shown_id(&queue), Some("a"));
    assert_eq!(queue.snapshot().waiting_count, 1);
}

#[test]
fn permission_request_preempts_verifying_and_preserves_original_arrival_order() {
    let mut queue = PromptQueue::default();
    let now = t0();
    start_check(&mut queue, "first.test", "v1");
    start_check(&mut queue, "second.test", "v2");
    queue.apply_event(needs_permission("ask1.test", "p1"), now);
    assert_eq!(shown_id(&queue), Some("p1"));
    assert_eq!(queue.snapshot().waiting_count, 2);

    // Dismiss p1 -> v1 resumes (it arrived before v2).
    queue.dismiss_shown();
    assert_eq!(shown_id(&queue), Some("v1"));

    // Preempt v1 again alongside a third verifying check v3; original FIFO order stays v1, v2, v3.
    start_check(&mut queue, "third.test", "v3");
    queue.apply_event(needs_permission("ask2.test", "p2"), now);
    assert_eq!(shown_id(&queue), Some("p2"));
    queue.dismiss_shown();
    assert_eq!(shown_id(&queue), Some("v1"));
    queue.apply_event(dismissed("v1"), now);
    assert_eq!(shown_id(&queue), Some("v2"));
    queue.apply_event(dismissed("v2"), now);
    assert_eq!(shown_id(&queue), Some("v3"));
}

#[test]
fn permission_prompt_is_never_preempted_and_outranks_failed_and_verifying() {
    let mut queue = PromptQueue::default();
    let now = t0();
    queue.apply_event(needs_permission("a.test", "a"), now);
    start_check(&mut queue, "b.test", "b");
    queue.apply_event(failed("d.test", "d", "closed", true), now);
    queue.apply_event(needs_permission("c.test", "c"), now);
    assert_eq!(shown_id(&queue), Some("a"));

    queue.dismiss_shown();
    assert_eq!(shown_id(&queue), Some("c"), "permission first");
    queue.dismiss_shown();
    assert_eq!(shown_id(&queue), Some("d"), "then failure");
    queue.dismiss_shown();
    assert_eq!(shown_id(&queue), Some("b"), "then verifying");
}

#[test]
fn check_that_ends_before_its_turn_is_dropped_silently() {
    let mut queue = PromptQueue::default();
    let now = t0();
    queue.apply_event(needs_permission("a.test", "a"), now);
    start_check(&mut queue, "b.test", "b");
    let pass_outcome = queue.apply_event(passed("b.test", "b"), now);
    assert!(pass_outcome.passed);
    assert!(pass_outcome.changed, "waiting count decreased from 1 to 0");
    assert_eq!(queue.snapshot().waiting_count, 0);
    assert_eq!(shown_id(&queue), Some("a"));

    start_check(&mut queue, "c.test", "c");
    queue.apply_event(dismissed("c"), now);
    assert_eq!(queue.snapshot().waiting_count, 0);
    assert_eq!(shown_id(&queue), Some("a"));
}

#[test]
fn passed_banner_immediately_yields_to_waiting_verifying_check() {
    let mut queue = PromptQueue::default();
    let now = t0();
    start_check(&mut queue, "films.test", "r1");
    start_check(&mut queue, "other.site", "r2");

    let outcome = queue.apply_event(passed("films.test", "r1"), now);
    assert!(outcome.passed);
    assert!(outcome.changed);
    assert_eq!(shown_id(&queue), Some("r2"));
    assert_eq!(queue.snapshot().phase, BannerPhase::Verifying);
    assert_eq!(queue.snapshot().host, "other.site");
    assert_eq!(queue.snapshot().waiting_count, 0);
}

#[test]
fn passed_banner_immediately_yields_to_waiting_failed_check() {
    let mut queue = PromptQueue::default();
    let now = t0();
    start_check(&mut queue, "films.test", "r1");
    queue.apply_event(failed("other.site", "r2", "closed", true), now);

    let outcome = queue.apply_event(passed("films.test", "r1"), now);
    assert!(outcome.passed);
    assert_eq!(shown_id(&queue), Some("r2"));
    assert_eq!(queue.snapshot().phase, BannerPhase::Failed);
    assert_eq!(queue.snapshot().waiting_count, 0);
}

#[test]
fn passed_banner_immediately_yields_to_waiting_permission_check_and_is_not_restored() {
    let mut queue = PromptQueue::default();
    let now = t0();
    start_check(&mut queue, "films.test", "r1");
    queue.apply_event(passed("films.test", "r1"), now);
    assert_eq!(queue.snapshot().phase, BannerPhase::Verified);
    assert_eq!(queue.snapshot().host, "films.test");

    queue.apply_event(needs_permission("other.site", "r2"), now);
    assert_eq!(shown_id(&queue), Some("r2"));
    assert_eq!(queue.snapshot().phase, BannerPhase::NeedsPermission);
    assert_eq!(queue.snapshot().waiting_count, 0);
}

#[test]
fn incoming_verifying_or_failed_check_immediately_replaces_shown_verified_banner() {
    let mut queue = PromptQueue::default();
    let now = t0();
    start_check(&mut queue, "films.test", "r1");
    queue.apply_event(passed("films.test", "r1"), now);
    assert_eq!(queue.snapshot().phase, BannerPhase::Verified);

    // Same host or another host starting a verifying check must immediately replace Verified.
    start_check(&mut queue, "films.test", "r2");
    assert_eq!(shown_id(&queue), Some("r2"));
    assert_eq!(queue.snapshot().phase, BannerPhase::Verifying);
    assert_eq!(queue.snapshot().waiting_count, 0);

    // Passing r2 and receiving a Failed check must also immediately replace Verified.
    queue.apply_event(passed("films.test", "r2"), now);
    assert_eq!(queue.snapshot().phase, BannerPhase::Verified);
    queue.apply_event(failed("other.site", "r3", "timed out", true), now);
    assert_eq!(shown_id(&queue), Some("r3"));
    assert_eq!(queue.snapshot().phase, BannerPhase::Failed);
    assert_eq!(queue.snapshot().waiting_count, 0);
}

#[test]
fn verified_banner_expires_at_exact_deadline_and_never_sticks() {
    let mut queue = PromptQueue::default();
    let start = t0();
    start_check(&mut queue, "films.test", "r1");
    queue.apply_event(passed("films.test", "r1"), start);
    assert_eq!(queue.snapshot().phase, BannerPhase::Verified);

    assert!(
        !queue.expire(start + VERIFIED_SHOWN - Duration::from_millis(1)),
        "still visible just before the deadline"
    );
    assert_eq!(queue.snapshot().phase, BannerPhase::Verified);

    assert!(
        queue.expire(start + VERIFIED_SHOWN),
        "expires deterministically at the exact deadline"
    );
    assert_eq!(queue.snapshot().phase, BannerPhase::Hidden);
    assert!(!queue.expire(start + VERIFIED_SHOWN + Duration::from_secs(1)));
}

#[test]
fn expire_does_nothing_for_active_prompts() {
    let mut queue = PromptQueue::default();
    let start = t0();
    let later = start + Duration::from_secs(600);
    for event in [
        needs_permission("a.test", "r1"),
        shown_on_card("b.test", "r2"),
        failed("c.test", "r3", "err", true),
    ] {
        let mut q = PromptQueue::default();
        q.apply_event(event, start);
        assert!(!q.expire(later));
        assert_ne!(q.snapshot().phase, BannerPhase::Hidden);
    }
    assert!(!queue.expire(later));
}

#[test]
fn new_check_or_pass_for_same_host_clears_stale_failed_prompt() {
    let mut queue = PromptQueue::default();
    let now = t0();
    queue.apply_event(failed("Films.TEST", "old", "closed", true), now);
    queue.apply_event(failed("other.site", "other", "closed", true), now);
    assert_eq!(shown_id(&queue), Some("old"));

    // New verifying check for same host (different case) clears stale failure and takes over.
    start_check(&mut queue, "films.test", "fresh");
    assert_eq!(
        shown_id(&queue),
        Some("other"),
        "other host failure outranks verifying"
    );
    assert_eq!(queue.snapshot().waiting_count, 1);

    // Passing for other.site under a different request id clears other.site's stale failure too.
    queue.apply_event(passed("OTHER.SITE", "other-pass"), now);
    assert_eq!(shown_id(&queue), Some("fresh"));
    assert_eq!(queue.snapshot().phase, BannerPhase::Verifying);
    assert_eq!(queue.snapshot().waiting_count, 0);

    // Waiting failure for same host is also cleared when a NeedsPermission arrives for that host.
    queue.apply_event(failed("films.test", "f-wait", "err", true), now);
    queue.apply_event(needs_permission("films.test", "p-new"), now);
    assert_eq!(shown_id(&queue), Some("p-new"));
    assert_eq!(
        queue.snapshot().waiting_count,
        1,
        "only fresh verifying remains"
    );
}

#[test]
fn primary_action_maps_each_phase_and_ignores_non_retryable_or_verified() {
    let mut queue = PromptQueue::default();
    let now = t0();

    queue.apply_event(needs_permission("a.test", "r1"), now);
    assert_eq!(
        queue.primary_action(),
        Some(BannerCommand::Verify { id: "r1".into() })
    );

    start_check(&mut queue, "a.test", "r1");
    assert_eq!(
        queue.primary_action(),
        Some(BannerCommand::Show { id: "r1".into() })
    );

    queue.apply_event(failed("a.test", "r1", "closed", true), now);
    assert_eq!(
        queue.primary_action(),
        Some(BannerCommand::Retry { id: "r1".into() })
    );

    queue.apply_event(failed("a.test", "r1", "unsupported", false), now);
    assert_eq!(queue.primary_action(), None);

    start_check(&mut queue, "a.test", "r1");
    queue.apply_event(passed("a.test", "r1"), now);
    assert_eq!(queue.primary_action(), None);
}

#[test]
fn dismissing_verified_banner_emits_no_watcher_command() {
    let mut queue = PromptQueue::default();
    let now = t0();
    start_check(&mut queue, "films.test", "r1");
    queue.apply_event(passed("films.test", "r1"), now);
    assert_eq!(queue.snapshot().phase, BannerPhase::Verified);

    assert_eq!(queue.dismiss_shown(), None);
    assert_eq!(queue.snapshot().phase, BannerPhase::Hidden);
}

#[test]
fn begin_retry_validates_id_and_retryable_phase() {
    let mut queue = PromptQueue::default();
    let now = t0();
    queue.apply_event(failed("a.test", "r1", "blocked", false), now);
    assert!(!queue.begin_retry("r1", "retry-1".into()));

    queue.apply_event(failed("a.test", "r1", "closed", true), now);
    assert!(!queue.begin_retry("wrong", "retry-1".into()));
    assert!(queue.begin_retry("r1", "retry-1".into()));
    let snap = queue.snapshot();
    assert_eq!(
        (
            shown_id(&queue),
            snap.phase,
            snap.message.as_str(),
            snap.can_retry
        ),
        (Some("retry-1"), BannerPhase::Verifying, "", false)
    );
}

#[test]
fn begin_retry_reconciles_with_waiting_permission_prompt() {
    let mut queue = PromptQueue::default();
    let now = t0();
    queue.apply_event(failed("a.test", "r1", "closed", true), now);
    queue.apply_event(needs_permission("b.test", "p1"), now);
    assert_eq!(shown_id(&queue), Some("r1"), "failed is not preempted");

    assert!(queue.begin_retry("r1", "retry-2".into()));
    assert_eq!(
        shown_id(&queue),
        Some("p1"),
        "retrying yields to waiting permission"
    );
    assert_eq!(queue.snapshot().waiting_count, 1);
}

#[test]
fn cycle_next_is_noop_when_only_lower_priority_waits_or_verified_shown() {
    let mut queue = PromptQueue::default();
    let now = t0();
    queue.apply_event(needs_permission("a.test", "p1"), now);
    start_check(&mut queue, "b.test", "v1");
    assert_eq!(
        (queue.snapshot().can_cycle, queue.cycle_next()),
        (false, false)
    );
    assert_eq!(shown_id(&queue), Some("p1"));

    queue.dismiss_shown();
    queue.apply_event(passed("b.test", "v1"), now);
    assert!(!queue.cycle_next());
}

#[test]
fn cycle_next_rotates_same_priority_tier_round_robin() {
    let mut queue = PromptQueue::default();
    for (host, id) in [("one.test", "v1"), ("two.test", "v2"), ("three.test", "v3")] {
        start_check(&mut queue, host, id);
    }
    assert!(queue.snapshot().can_cycle);
    let mut seen = vec![shown_id(&queue).unwrap().to_owned()];
    for _ in 0..3 {
        assert!(queue.cycle_next());
        seen.push(shown_id(&queue).unwrap().to_owned());
    }
    assert_eq!(seen, ["v1", "v2", "v3", "v1"]);
}

#[test]
fn snapshot_projects_failed_reason_and_retry_flag() {
    let mut queue = PromptQueue::default();
    let now = t0();
    queue.apply_event(failed("site.test", "r1", "window closed", true), now);
    assert_eq!(
        queue.snapshot(),
        BannerSnapshot {
            phase: BannerPhase::Failed,
            host: "site.test".into(),
            message: "window closed".into(),
            can_retry: true,
            needs_input: false,
            can_load_again: false,
            waiting_count: 0,
            can_cycle: false,
        }
    );
}

#[test]
fn needs_input_preempts_verifying_and_triggers_show_action() {
    let mut queue = PromptQueue::default();
    let now = t0();
    start_check(&mut queue, "first.test", "r1");
    assert_eq!(queue.snapshot().phase, BannerPhase::Verifying);
    let outcome = queue.apply_event(
        CloudflareEvent::NeedsInput {
            host: "second.test".into(),
            id: "r2".into(),
        },
        now,
    );
    assert!(outcome.changed);
    assert_eq!(queue.snapshot().phase, BannerPhase::NeedsInput);
    assert_eq!(shown_id(&queue), Some("r2"));
    assert_eq!(
        queue.primary_action(),
        Some(BannerCommand::Show { id: "r2".into() })
    );
    // NeedsInput does not yield to Verifying, and NeedsPermission takes priority over NeedsInput in the queue.
    start_check(&mut queue, "third.test", "r3");
    assert_eq!(shown_id(&queue), Some("r2"));
    queue.apply_event(needs_permission("fourth.test", "r4"), now);
    assert_eq!(
        shown_id(&queue),
        Some("r2"),
        "active NeedsInput does not abruptly jump"
    );
    assert_eq!(
        queue.dismiss_shown(),
        Some(BannerCommand::Dismiss { id: "r2".into() })
    );
    assert_eq!(
        shown_id(&queue),
        Some("r4"),
        "NeedsPermission outranks queued Verifying"
    );
}

#[test]
fn same_request_upgrades_from_verifying_to_needs_input_in_place_and_settles_on_pass() {
    let mut queue = PromptQueue::default();
    let now = t0();
    start_check(&mut queue, "site.test", "r1");
    let upgrade = queue.apply_event(
        CloudflareEvent::NeedsInput {
            host: "site.test".into(),
            id: "r1".into(),
        },
        now,
    );
    assert!(upgrade.changed);
    assert_eq!(queue.snapshot().phase, BannerPhase::NeedsInput);
    assert_eq!(queue.snapshot().waiting_count, 0);
    let done = queue.apply_event(passed("site.test", "r1"), now);
    assert!(done.passed);
    assert_eq!(queue.snapshot().phase, BannerPhase::Verified);
}

#[test]
fn a_check_that_begins_by_itself_is_not_announced() {
    let (mut queue, now) = (PromptQueue::default(), t0());
    assert!(!queue.apply_event(verifying("a.test", "a"), now).changed);
    assert_eq!(queue.snapshot(), BannerSnapshot::hidden());
    assert!(queue.is_checking());
    let outcome = queue.apply_event(passed("a.test", "a"), now);
    assert!(outcome.passed);
    assert!(!outcome.changed, "it passes as quietly as it began");
    assert!(!queue.is_checking());
}

#[test]
fn a_quiet_check_never_hides_what_the_viewer_should_see() {
    let (mut queue, now) = (PromptQueue::default(), t0());
    queue.apply_event(verifying("quiet.test", "q"), now);
    queue.apply_event(failed("b.test", "b", "closed", true), now);
    assert_eq!(queue.snapshot().phase, BannerPhase::Failed);
    assert_eq!(queue.snapshot().waiting_count, 0);
    queue.dismiss_shown();
    start_check(&mut queue, "c.test", "c");
    queue.apply_event(passed("c.test", "c"), now);
    assert_eq!(queue.snapshot().phase, BannerPhase::Verified);
    queue.apply_event(verifying("d.test", "d"), now);
    assert_eq!(queue.snapshot().phase, BannerPhase::Verified);
}

#[test]
fn the_check_on_the_card_comes_before_everything_else() {
    let (mut queue, now) = (PromptQueue::default(), t0());
    queue.apply_event(needs_permission("ask.test", "p"), now);
    queue.apply_event(verifying("card.test", "c"), now);
    queue.apply_event(verifying("next.test", "n"), now);
    queue.apply_event(shown_on_card("card.test", "c"), now);
    let card = queue.snapshot();
    assert_eq!(
        (card.phase, card.host.as_str()),
        (BannerPhase::OnCard, "card.test")
    );
    assert!(card.needs_input);
    assert_eq!(
        card.waiting_count, 1,
        "a check without a page for the viewer is not announced"
    );

    queue.apply_event(verifying("card.test", "c"), now);
    assert!(
        queue.snapshot().needs_input,
        "a repeated start changes nothing"
    );

    queue.apply_event(passed("card.test", "c"), now);
    assert_eq!(shown_id(&queue), Some("p"));
}

#[test]
fn a_check_without_a_page_for_the_viewer_is_not_announced() {
    let (mut queue, now) = (PromptQueue::default(), t0());
    queue.apply_event(verifying("a.test", "a"), now);
    queue.apply_event(checking("a.test", "a"), now);
    assert_eq!(queue.snapshot().phase, BannerPhase::Hidden);
    assert_eq!(queue.needing_viewer(), 0);

    queue.apply_event(needs_input("a.test", "a"), now);
    assert_eq!(queue.snapshot().phase, BannerPhase::NeedsInput, "once more");
    queue.apply_event(checking("a.test", "a"), now);
    let passed = queue.apply_event(passed("a.test", "a"), now);
    assert!(passed.passed && !passed.changed, "nothing is announced");
    assert!(!queue.is_checking());
}

#[test]
fn the_card_stays_a_moment_longer_after_a_tick() {
    let now = t0();
    let mut queue = ticked(now);
    let after = queue.snapshot();
    assert_eq!(after.phase, BannerPhase::OnCard);
    assert!(!after.needs_input, "nothing is left to do");
    assert!(!queue.expire(now + CARD_LINGERS - Duration::from_millis(1)));
    assert!(queue.expire(now + CARD_LINGERS));
    assert_eq!(queue.snapshot().phase, BannerPhase::Hidden);
    assert!(queue.is_checking());
}

/// A queue whose check `a` was just ticked on the card.
fn ticked(now: Instant) -> PromptQueue {
    let mut queue = PromptQueue::default();
    queue.apply_event(needs_input("a.test", "a"), now);
    queue.apply_event(shown_on_card("a.test", "a"), now);
    queue.apply_event(checking("a.test", "a"), now);
    queue
}

#[test]
fn the_card_stays_open_when_the_site_asks_once_more() {
    let now = t0();
    let mut queue = ticked(now);
    assert_eq!(queue.needing_viewer(), 1, "the card over a video stays too");
    queue.apply_event(checking("a.test", "a"), now + CARD_LINGERS / 2);
    for event in [needs_input("a.test", "a"), shown_on_card("a.test", "a")] {
        queue.apply_event(event, now);
        let snapshot = queue.snapshot();
        assert_eq!(snapshot.phase, BannerPhase::OnCard);
        assert!(snapshot.needs_input);
    }
    assert!(!queue.expire(now + CARD_LINGERS), "the page is back");
}

#[test]
fn the_card_closes_without_a_word_when_the_tick_was_accepted() {
    let now = t0();
    let mut queue = ticked(now);
    let outcome = queue.apply_event(passed("a.test", "a"), now);
    assert!(outcome.passed && outcome.changed);
    assert_eq!(queue.snapshot().phase, BannerPhase::Hidden);
}

#[test]
fn a_card_between_two_pages_goes_to_the_next_site_at_once() {
    let now = t0();
    let mut queue = ticked(now);
    queue.apply_event(needs_input("b.test", "b"), now);
    assert_eq!(shown_id(&queue), Some("a"), "b is not on the card yet");
    queue.apply_event(shown_on_card("b.test", "b"), now);
    assert_eq!(shown_id(&queue), Some("b"));
    assert!(queue.snapshot().needs_input);
    assert_eq!(queue.snapshot().waiting_count, 0, "a has no page");
}

#[test]
fn the_card_waits_a_little_longer_for_an_answer_than_the_check_program() {
    let now = t0();
    let mut queue = ticked(now);
    queue.apply_event(needs_input("b.test", "b"), now);
    assert!(!queue.expire(now + cloudflare_bridge::ANSWER_TIME));
    assert_eq!(
        shown_id(&queue),
        Some("a"),
        "the site still has to answer; the next one is not announced yet"
    );
    assert!(!queue.snapshot().needs_input);
}

#[test]
fn only_the_check_the_viewer_asked_for_is_on_the_card() {
    let (mut queue, now) = (PromptQueue::default(), t0());
    for event in [
        needs_input("a.test", "a"),
        shown_on_card("a.test", "a"),
        needs_input("b.test", "b"),
        shown_on_card("b.test", "b"),
    ] {
        queue.apply_event(event, now);
    }
    assert_eq!(shown_id(&queue), Some("b"));
    let snapshot = queue.snapshot();
    assert!(snapshot.needs_input && snapshot.phase == BannerPhase::OnCard);
    assert_eq!(snapshot.waiting_count, 1, "a waits for its turn again");
}

#[test]
fn an_empty_card_that_is_closed_does_not_come_back_by_itself() {
    let mut queue = ticked(t0());
    assert!(queue.primary_action().is_none());
    assert!(queue.card_closed());
    assert_eq!(queue.snapshot().phase, BannerPhase::Hidden);
    assert_eq!(queue.needing_viewer(), 0);
}

#[test]
fn a_check_the_viewer_started_stays_on_show_while_it_runs() {
    let (mut queue, now) = (PromptQueue::default(), t0());
    queue.apply_event(needs_permission("a.test", "a"), now);
    queue.apply_event(verifying("a.test", "a"), now);
    queue.apply_event(checking("a.test", "a"), now);
    assert_eq!(queue.snapshot().phase, BannerPhase::Verifying);
}

#[test]
fn a_check_waits_for_the_viewer_while_the_card_is_closed() {
    let (mut queue, now) = (PromptQueue::default(), t0());
    queue.apply_event(shown_on_card("a.test", "a"), now);
    queue.apply_event(needs_input("b.test", "b"), now);
    assert_eq!(queue.needing_viewer(), 2);
    assert!(queue.card_closed());
    assert!(!queue.card_closed(), "only once");
    assert_eq!(queue.snapshot().phase, BannerPhase::NeedsInput);
    assert_eq!(queue.needing_viewer(), 2);

    queue.apply_event(shown_on_card("a.test", "a"), now);
    assert!(
        queue.snapshot().needs_input,
        "it already waited for the viewer"
    );
    queue.apply_event(dismissed("a"), now);
    queue.apply_event(dismissed("b"), now);
    assert_eq!(queue.needing_viewer(), 0);
}

#[test]
fn a_page_in_which_nothing_happens_can_be_loaded_again_once() {
    let (mut queue, now) = (PromptQueue::default(), t0());
    let still = |is_still| CloudflareEvent::StandsStill {
        id: "a".into(),
        is_still,
    };
    queue.apply_event(needs_input("a.test", "a"), now);
    queue.apply_event(still(true), now);
    assert!(!queue.snapshot().can_load_again, "it is not on the card");
    queue.apply_event(shown_on_card("a.test", "a"), now);
    assert_eq!(queue.load_again(), None, "nothing says it is stuck");
    assert!(queue.apply_event(still(true), now).changed);
    assert!(queue.snapshot().can_load_again);
    queue.apply_event(still(false), now);
    assert!(!queue.snapshot().can_load_again, "something happened");

    queue.apply_event(still(true), now);
    let command = BannerCommand::LoadAgain { id: "a".into() };
    assert_eq!(queue.load_again(), Some(command));
    assert_eq!(queue.load_again(), None);
    assert_eq!(queue.snapshot().phase, BannerPhase::OnCard, "it stays");
}

#[test]
fn a_late_pass_is_reported_as_late() {
    let (mut queue, now) = (PromptQueue::default(), t0());
    let late = CloudflareEvent::Passed {
        host: "a.test".into(),
        id: "a".into(),
        too_late: true,
    };
    assert!(queue.apply_event(late, now).passed_late);
    assert!(!queue.apply_event(passed("a.test", "a"), now).passed_late);
}

#[test]
fn failures_are_forgotten_for_a_video_and_everything_else_stays() {
    let (mut queue, now) = (PromptQueue::default(), t0());
    assert!(queue.forget_failures().is_empty());
    queue.apply_event(failed("a.test", "a", "closed", true), now);
    queue.apply_event(needs_permission("b.test", "b"), now);
    queue.apply_event(failed("c.test", "c", "refused", false), now);
    queue.apply_event(verifying("d.test", "d"), now);
    assert_eq!(queue.snapshot().phase, BannerPhase::Failed);

    assert_eq!(queue.forget_failures(), ["a", "c"]);
    let left = queue.snapshot();
    assert_eq!(
        (left.phase, left.host.as_str()),
        (BannerPhase::NeedsPermission, "b.test")
    );
    assert_eq!(left.waiting_count, 0);
    queue.dismiss_shown();
    assert!(queue.is_checking(), "a check that is not announced goes on");
    assert!(queue.forget_failures().is_empty(), "each only once");
}

/// In the player a button with a count stands in for the bar: it counts exactly the checks for
/// which the bar has something to press, but for a failure and a check the viewer started.
#[test]
fn the_player_counts_every_check_that_asks_something_of_the_viewer() {
    let until = t0();
    let failed = |can_retry| PromptPhase::Failed {
        reason: "closed".into(),
        can_retry,
    };
    let phases = [
        (PromptPhase::OnCard { stands_still: true }, 1),
        (
            PromptPhase::OnCard {
                stands_still: false,
            },
            1,
        ),
        (PromptPhase::BetweenPages { until }, 1),
        (PromptPhase::NeedsPermission, 1),
        (PromptPhase::NeedsInput, 1),
        (PromptPhase::Starting, 0),
        (PromptPhase::Verifying, 0),
        (PromptPhase::Verified { until }, 0),
        (failed(true), 0),
        (failed(false), 0),
    ];
    for (phase, counted) in phases {
        let mut queue = PromptQueue::default();
        queue.raise_phase("a".into(), "a.test".into(), phase.clone());
        queue.reconcile();
        assert_eq!(queue.needing_viewer(), counted, "shown: {phase:?}");
        queue.raise_phase(
            "b".into(),
            "b.test".into(),
            PromptPhase::OnCard {
                stands_still: false,
            },
        );
        assert_eq!(queue.needing_viewer(), counted + 1, "with another");
    }
}
