use cloudflare_bridge::{CloudflareEvent, CHECK_REFUSED};

use super::*;
use crate::bridge::cloudflare_drain::tell_lost_check_in_player;
use crate::bridge::stream_events::start_ready_stream;
use crate::bridge::test_bridge::TestBridge;
use crate::bridge::title_search::SearchSummary;

const QUIET: RefetchMoment = RefetchMoment {
    is_checking: false,
    is_searching: false,
    is_playing: true,
};

#[test]
fn a_late_pass_starts_one_search_once_everything_is_settled() {
    let mut card = CheckCardSession::default();
    assert_eq!(card.take_refetch(QUIET), None, "nothing passed late");
    card.note_late_pass();
    for busy in [
        RefetchMoment {
            is_checking: true,
            ..QUIET
        },
        RefetchMoment {
            is_searching: true,
            ..QUIET
        },
    ] {
        assert_eq!(card.take_refetch(busy), None, "{busy:?}");
    }
    assert_eq!(card.take_refetch(QUIET), Some(Refetch::Sources));
    assert_eq!(card.take_refetch(QUIET), None, "once");
}

#[test]
fn late_passes_cannot_keep_the_search_going() {
    let mut card = CheckCardSession::default();
    for _ in 0..MAX_REFETCHES {
        card.note_late_pass();
        assert_eq!(card.take_refetch(QUIET), Some(Refetch::Sources));
    }
    card.note_late_pass();
    assert_eq!(card.take_refetch(QUIET), None);
    card.reset_for_video();
    card.note_late_pass();
    assert!(
        card.take_refetch(QUIET).is_some(),
        "the next video starts afresh"
    );
}

#[test]
fn a_late_pass_is_for_the_search_when_no_video_plays() {
    let mut card = CheckCardSession::default();
    card.note_late_pass();
    let closed = RefetchMoment {
        is_playing: false,
        ..QUIET
    };
    assert_eq!(card.take_refetch(closed), Some(Refetch::Search));
    assert_eq!(card.take_refetch(QUIET), None);
}

#[test]
fn the_card_has_no_room_over_a_dialog_or_an_undisturbed_video() {
    let bridge = TestBridge::new("card_room");
    let (ctx, ui) = (&bridge.ctx, &bridge.ui);
    assert!(has_room(ctx, ui));
    ui.set_show_wipe_confirm(true);
    assert!(!has_room(ctx, ui));
    ui.set_show_wipe_confirm(false);
    ui.global::<PluginSettingsDialog>().set_open(true);
    assert!(!has_room(ctx, ui));
    ui.global::<PluginSettingsDialog>().set_open(false);
    ui.set_player_open(true);
    assert!(!has_room(ctx, ui));
    ctx.session.borrow_mut().check_card.in_player = true;
    assert!(has_room(ctx, ui), "the viewer asked for it");
}

#[test]
fn the_player_says_how_many_sites_wait_and_closes_the_card_after_the_last() {
    let bridge = TestBridge::new("card_player");
    let (ctx, ui) = (&bridge.ctx, &bridge.ui);
    wire_check_card(ctx, ui);
    ui.set_player_open(true);
    let now = std::time::Instant::now();
    for id in ["a", "b"] {
        let event = CloudflareEvent::NeedsInput {
            host: format!("{id}.test"),
            id: id.to_owned(),
        };
        ctx.prompts.borrow_mut().apply_event(event, now);
    }
    sync_check_card(ctx, ui);
    let banner = ui.global::<CloudflareBannerState>();
    assert_eq!(banner.get_player_count(), 2);
    banner.invoke_open_in_player();
    assert!(ctx.session.borrow().check_card.in_player);
    for id in ["a", "b"] {
        let event = CloudflareEvent::Dismissed { id: id.to_owned() };
        ctx.prompts.borrow_mut().apply_event(event, now);
    }
    sync_check_card(ctx, ui);
    assert_eq!(banner.get_player_count(), 0);
    assert!(!ctx.session.borrow().check_card.in_player);
}

#[test]
fn a_viewer_who_looked_at_a_check_over_a_video_hears_why_the_card_closed() {
    let bridge = TestBridge::new("card_refused");
    let ui = &bridge.ui;
    let failed = |reason: &str| CloudflareEvent::Failed {
        host: "strict.test".into(),
        id: "r".into(),
        reason: reason.to_owned(),
        retry: false,
    };
    tell_lost_check_in_player(ui, &[failed(CHECK_REFUSED)]);
    assert_eq!(ui.get_player_feedback(), "", "the banner says it");
    ui.set_player_open(true);
    tell_lost_check_in_player(ui, &[failed("the check was not passed in time")]);
    assert_eq!(ui.get_player_feedback(), "");
    tell_lost_check_in_player(ui, &[failed(CHECK_REFUSED)]);
    assert!(ui.get_player_feedback().contains("does not accept"));
}

#[test]
fn the_card_can_be_made_larger_and_smaller() {
    let bridge = TestBridge::new("card_size");
    let (ctx, ui) = (&bridge.ctx, &bridge.ui);
    wire_check_card(ctx, ui);
    let width = |larger| {
        ctx.session.borrow_mut().check_card.larger = larger;
        show_layout(ctx, ui).width
    };
    assert!(width(true) >= width(false));
    let card = ui.global::<CheckCardState>();
    card.invoke_toggle_size();
    assert!(ctx.session.borrow().check_card.larger);
    card.invoke_toggle_size();
    assert!(!ctx.session.borrow().check_card.larger);
}

#[test]
fn the_viewer_can_load_a_page_again_in_which_nothing_happens() {
    let bridge = TestBridge::new("card_again");
    let (ctx, ui) = (&bridge.ctx, &bridge.ui);
    wire_check_card(ctx, ui);
    let banner = ui.global::<CloudflareBannerState>();
    let hear = |event| {
        let now = std::time::Instant::now();
        let mut prompts = ctx.prompts.borrow_mut();
        prompts.apply_event(event, now);
        render_banner(ui, &prompts);
    };
    hear(CloudflareEvent::Shown {
        host: "a.test".into(),
        id: "a".into(),
    });
    assert!(!banner.get_can_load_again(), "it may be at work");
    hear(CloudflareEvent::StandsStill {
        id: "a".into(),
        is_still: true,
    });
    assert!(banner.get_can_load_again());
    ui.global::<CheckCardState>().invoke_load_again();
    assert!(!banner.get_can_load_again(), "once");
}

#[test]
fn a_search_that_missed_a_provider_is_repeated_once() {
    let bridge = TestBridge::new("card_search");
    let (ctx, ui) = (&bridge.ctx, &bridge.ui);
    ui.set_tab(2);
    let search = |failed: &[&str]| {
        ctx.session.borrow_mut().last_search = Some(SearchSummary {
            query: "film".to_owned(),
            failed: failed.iter().map(|name| (*name).to_owned()).collect(),
            asked: 2,
            ..SearchSummary::default()
        });
        ui.set_search_loading(false);
        ctx.session.borrow_mut().check_card.note_late_pass();
        refetch_after_late_pass(ctx, ui);
        ui.get_search_loading()
    };
    assert!(!search(&[]), "every provider answered");
    assert!(search(&["ExampleTube"]));
    assert!(!search(&["ExampleTube"]), "once per search");
}

#[test]
fn opening_the_card_over_a_video_is_the_go_ahead() {
    let now = std::time::Instant::now();
    let mut queue = crate::cloudflare_prompts::PromptQueue::default();
    for id in ["a", "b"] {
        let event = CloudflareEvent::NeedsPermission {
            host: format!("{id}.test"),
            id: id.to_owned(),
        };
        queue.apply_event(event, now);
    }
    let shown = CloudflareEvent::Shown {
        host: "a.test".into(),
        id: "a".into(),
    };
    queue.apply_event(shown, now);
    assert_eq!(queue.awaiting_permission(), ["b"]);
}

#[test]
fn the_card_over_a_video_stays_asked_for_while_the_approved_check_starts() {
    let bridge = TestBridge::new("card_approved");
    let (ctx, ui) = (&bridge.ctx, &bridge.ui);
    wire_check_card(ctx, ui);
    ui.set_player_open(true);
    let now = std::time::Instant::now();
    let (host, id) = (String::from("a.test"), String::from("a"));
    let hear = |event| {
        ctx.prompts.borrow_mut().apply_event(event, now);
        sync_check_card(ctx, ui);
    };
    hear(CloudflareEvent::NeedsPermission {
        host: host.clone(),
        id: id.clone(),
    });
    ui.global::<CloudflareBannerState>().invoke_open_in_player();
    hear(CloudflareEvent::Verifying {
        host,
        id: id.clone(),
    });
    assert!(
        ctx.session.borrow().check_card.in_player,
        "the viewer need not ask twice for the same check"
    );
    hear(CloudflareEvent::Dismissed { id });
    assert!(!ctx.session.borrow().check_card.in_player);
}

/// Whether starting the first source puts site checks on hold. Quiet mode also arms the timer that
/// closes the check program, which is what shows here.
fn is_quiet_after_start(label: &str, still_loading: bool) -> bool {
    let bridge = TestBridge::new(label);
    let (ctx, ui) = (&bridge.ctx, &bridge.ui);
    {
        let mut session = ctx.session.borrow_mut();
        session.sources_loading = still_loading;
        session.links = vec![core_model::PlayableLink::default()];
    }
    start_ready_stream(ctx, ui, 0);
    let later = std::time::Instant::now() + std::time::Duration::from_secs(60);
    let mut session = ctx.session.borrow_mut();
    session.playback_helper_parker.take_due(later)
}

/// A site whose check comes up while sources still load must not be refused just because the
/// first source already plays.
#[test]
fn checks_go_on_while_sources_still_load_behind_the_video() {
    assert!(!is_quiet_after_start("card_quiet_loading", true));
}

#[test]
fn checks_wait_once_a_video_plays_with_every_source_known() {
    assert!(is_quiet_after_start("card_quiet_settled", false));
}
