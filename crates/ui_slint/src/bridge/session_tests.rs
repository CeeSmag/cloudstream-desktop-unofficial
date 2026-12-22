use super::*;

#[test]
fn abandon_open_cancels_open_skips_and_waiting_seeks() {
    let mut session = Session::default();
    let open = session.tickets.issue(RequestKind::Open);
    let skips = session.tickets.issue(RequestKind::Skips);
    let _ = session.seeks.press(1_000, std::time::Instant::now());
    let _ = session.seeks.press(2_000, std::time::Instant::now());
    assert!(session.seeks.pending().is_some());
    session.abandon_open();
    assert!(!session.tickets.is_current(open));
    assert!(!session.tickets.is_current(skips));
    assert!(session.seeks.pending().is_none());
    assert!(session
        .control
        .cancel
        .load(std::sync::atomic::Ordering::SeqCst));
}

#[test]
fn reset_for_new_open_clears_timeline_skips_seeks_and_checks() {
    let mut session = Session::default();
    let skips = session.tickets.issue(RequestKind::Skips);
    session.timeline.read_for = Some(1_400_000);
    session.source_checks = vec![crate::playback_watch::SourceCheck::Working];
    let _ = session.seeks.press(1_000, std::time::Instant::now());
    let _ = session.seeks.press(2_000, std::time::Instant::now());
    session.reset_for_new_open();
    assert!(!session.tickets.is_current(skips));
    assert_eq!(session.timeline.read_for, None);
    assert!(session.source_checks.is_empty());
    assert!(session.seeks.pending().is_none());
}

#[test]
fn begin_source_refresh_cancels_prior_control_and_issues_new_ticket() {
    use std::sync::atomic::Ordering;
    let mut session = Session::default();
    let prior_control = session.control.clone();
    let prior = session.tickets.issue(RequestKind::Open);
    let (control, ticket) = session.begin_source_refresh();
    assert!(prior_control.cancel.load(Ordering::SeqCst));
    assert!(!session.tickets.is_current(prior));
    assert!(session.tickets.is_current(ticket));
    assert!(!control.cancel.load(Ordering::SeqCst));
}

#[test]
fn focus_transitions_drive_auto_and_manual_modes() {
    use playback_session::CheckPriority;

    let dir = std::env::temp_dir().join(format!("cs_session_modes_{}", std::process::id()));
    let mut session = Session::default();
    session.reset_for_new_open();
    attach_instant_delivery(&mut session, &dir);
    assert_eq!(
        (session.load_focus, session.control.check_priority()),
        (LoadFocus::Auto, CheckPriority::Normal)
    );

    session.on_stream_ready_focus();
    assert!(matches!(
        session.control.check_priority(),
        CheckPriority::SubtitlesAuto { .. }
    ));

    session.apply_load_focus(LoadFocus::Sources, true);
    assert_eq!(
        (session.load_focus, session.control.check_priority()),
        (LoadFocus::Sources, CheckPriority::Normal)
    );

    session.apply_load_focus(LoadFocus::Subtitles, true);
    assert_eq!(
        (session.load_focus, session.control.check_priority()),
        (LoadFocus::Subtitles, CheckPriority::SubtitlesPinned)
    );

    session.apply_load_focus(LoadFocus::Auto, true);
    assert!(matches!(
        session.control.check_priority(),
        CheckPriority::SubtitlesAuto { .. }
    ));

    session.apply_load_focus(LoadFocus::Auto, false);
    assert_eq!(session.control.check_priority(), CheckPriority::Normal);
}

#[test]
fn focus_transitions_handle_fallback_and_subtitles_finished() {
    use playback_session::CheckPriority;

    let mut session = Session::default();
    session.reset_for_new_open();

    session.apply_load_focus(LoadFocus::Subtitles, true);
    assert_eq!(
        (
            session.on_playback_failed_focus(),
            session.control.check_priority()
        ),
        (LoadFocus::Auto, CheckPriority::Normal)
    );

    session.apply_load_focus(LoadFocus::Sources, true);
    assert_eq!(session.on_playback_failed_focus(), LoadFocus::Sources);
    assert!(!session.on_subtitles_finished_focus());

    session.apply_load_focus(LoadFocus::Subtitles, true);
    assert!(session.on_subtitles_finished_focus());
    assert_eq!(
        (session.load_focus, session.control.check_priority()),
        (LoadFocus::Auto, CheckPriority::Normal)
    );
}

#[test]
fn open_finished_cleanup_resets_loading_flags_and_focus() {
    let mut session = Session::default();
    session.reset_for_new_open();
    session.apply_load_focus(LoadFocus::Sources, true);
    session.on_open_finished_cleanup();
    assert_eq!(
        (
            session.sources_loading,
            session.sources_searching,
            session.load_focus
        ),
        (false, false, LoadFocus::Auto)
    );
}

fn attach_instant_delivery(session: &mut Session, dir: &std::path::Path) {
    use std::collections::HashSet;
    use std::sync::Arc;
    use std::time::Duration;
    use subtitle_store::{FetchError, LoadOptions, SubtitleCache, SubtitleFetcher, SubtitleLoader};

    struct InstantSub;
    impl SubtitleFetcher for InstantSub {
        fn fetch(&self, url: &str, _: &[(String, String)]) -> Result<Vec<u8>, FetchError> {
            Ok(format!("WEBVTT\n\n00:00.000 --> 00:05.000\n{url}\n").into_bytes())
        }
    }

    let cache = Arc::new(SubtitleCache::new(
        dir.to_path_buf(),
        Duration::from_secs(60),
    ));
    let loader = Arc::new(SubtitleLoader::new(
        cache,
        Arc::new(InstantSub),
        LoadOptions {
            attempts: 1,
            backoff: Duration::from_millis(1),
        },
    ));
    let pump = crate::background_work::EventPump::new(|| false);
    let ticket = session.tickets.issue(RequestKind::Open);
    let delivery =
        SubtitleDeliveryHandle::start(super::super::subtitle_delivery::DeliveryRequest {
            loader,
            title_key: "p\nt".into(),
            preferred: vec![player_api::ENGLISH],
            already_delivered: HashSet::new(),
            ticket,
            sender: pump.sender(),
        });
    session.subtitle_delivery = Some(delivery);
}

#[test]
fn without_subtitle_downloads_stream_ready_keeps_checking_sources() {
    use playback_session::CheckPriority;

    let mut session = Session::default();
    session.reset_for_new_open();
    assert!(session.subtitle_delivery.is_none());
    assert!(session.is_preferred_subtitles_satisfied());
    session.on_stream_ready_focus();
    assert_eq!(session.control.check_priority(), CheckPriority::Normal);
    session.apply_load_focus(LoadFocus::Auto, true);
    assert_eq!(session.control.check_priority(), CheckPriority::Normal);
}

#[test]
fn open_ticket_follows_refresh_and_is_cleared_on_close() {
    let mut session = Session::default();
    let (_, ticket) = session.begin_source_refresh();
    assert_eq!(session.open_ticket, Some(ticket));
    session.abandon_open();
    assert_eq!(session.open_ticket, None);
}

#[test]
fn subtitle_ready_focus_signals_open_control_when_preferred_satisfied() {
    use playback_session::CheckPriority;
    use std::time::Duration;

    let dir = std::env::temp_dir().join(format!("cs_session_focus_{}", std::process::id()));
    let mut session = Session::default();
    session.reset_for_new_open();
    attach_instant_delivery(&mut session, &dir);

    session.on_stream_ready_focus();
    assert!(matches!(
        session.control.check_priority(),
        CheckPriority::SubtitlesAuto { .. }
    ));
    session.apply_load_focus(LoadFocus::Sources, true);
    session.apply_load_focus(LoadFocus::Subtitles, true);
    session.on_playback_failed_focus();
    session.apply_load_focus(LoadFocus::Auto, true);
    if let Some(d) = &session.subtitle_delivery {
        d.submit(&[
            core_model::SubtitleTrack {
                lang: "English".into(),
                url: "https://s.test/1.vtt".into(),
                headers: None,
            },
            core_model::SubtitleTrack {
                lang: "English".into(),
                url: "https://s.test/2.vtt".into(),
                headers: None,
            },
        ]);
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        while !d.is_preferred_satisfied() && std::time::Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(5));
        }
    }
    session.on_subtitle_ready_focus();
    assert_eq!(session.control.check_priority(), CheckPriority::Normal);
    session.on_open_finished_cleanup();
    session.abandon_open();
    let _ = std::fs::remove_dir_all(dir);
}
