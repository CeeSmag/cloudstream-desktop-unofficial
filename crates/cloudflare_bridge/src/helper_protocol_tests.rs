use super::*;
use crate::{CardHost, PageAction, PagePoint};

#[test]
fn interactive_and_background_commands_have_distinct_wire_intent() {
    let background = HelperCommand::Verify(request());
    let line = format_command(&background).replacen("verify", "present", 1);
    let interactive = parse_command(&line).expect("presentation command");
    assert_ne!(interactive, background);
    assert_eq!(format_command(&interactive), line);
}

fn request() -> VerifyRequest {
    VerifyRequest {
        id: "ab-1".into(),
        host: "site.test".into(),
        url: "https://site.test/a?b=c".into(),
        method: "GET".into(),
        standalone: false,
        reason: Default::default(),
    }
}

#[test]
fn command_round_trip() {
    for command in [
        HelperCommand::Verify(request()),
        HelperCommand::Activate {
            host: "test.example".into(),
            id: "r1".into(),
        },
        HelperCommand::Resolve {
            id: "res-1".into(),
            clearance: None,
        },
        HelperCommand::Resolve {
            id: "res-2".into(),
            clearance: issued().cookies.pop(),
        },
        HelperCommand::CancelResolve { id: "res-1".into() },
        HelperCommand::LoadAgain { id: "r1".into() },
        HelperCommand::Card(CardPlacement {
            visible: true,
            host: CardHost::AppWindow(7),
            right: 1,
            bottom: 2,
            width: 3,
            height: 4,
        }),
        HelperCommand::Input(PageInput {
            page: 3,
            action: PageAction::Press(PagePoint { x: 20, y: 40 }),
        }),
        HelperCommand::DetailedLog(true),
        HelperCommand::DetailedLog(false),
        HelperCommand::Quit,
    ] {
        assert_eq!(parse_command(&format_command(&command)), Some(command));
    }
}

#[test]
fn command_unsafe_verify_is_refused() {
    assert_eq!(parse_command("verify\t../x\th\thttps://h/\n"), None);
    assert_eq!(parse_command("verify\ta\th\tfile:///etc/passwd\n"), None);
    assert_eq!(parse_command("verify\ta\th\n"), None);
    assert_eq!(parse_command("card\t1\t0\n"), None);
    assert_eq!(parse_command("input\t1\tpress\n"), None);
    assert_eq!(parse_command("dance\n"), None);
}

#[test]
fn status_round_trip_and_tabs_in_reason_are_flattened() {
    let statuses = [
        HelperStatus::WindowOpen {
            id: "r1".into(),
            host: "a.test".into(),
        },
        HelperStatus::Shown {
            id: "r1".into(),
            host: "a.test".into(),
        },
        HelperStatus::NeedsInput {
            id: "r1".into(),
            host: "a.test".into(),
        },
        HelperStatus::Passed {
            host: "a.test".into(),
            id: "r1".into(),
            issued: None,
        },
        HelperStatus::Failed {
            host: "a.test".into(),
            id: "r1".into(),
            reason: "closed\tby viewer".into(),
        },
        HelperStatus::Fetched {
            host: "a.test".into(),
            id: "f1".into(),
        },
        HelperStatus::Checking {
            host: "site.test".to_owned(),
            id: "r1".to_owned(),
        },
        HelperStatus::StandsStill {
            host: "site.test".to_owned(),
            id: "r1".to_owned(),
            is_still: true,
        },
        HelperStatus::StandsStill {
            host: "site.test".to_owned(),
            id: "r1".to_owned(),
            is_still: false,
        },
    ];
    let parsed: Vec<_> = statuses
        .iter()
        .map(|status| parse_status(&format_status(status)))
        .collect();
    assert_eq!(parsed[0], Some(statuses[0].clone()));
    assert_eq!(parsed[1], Some(statuses[1].clone()));
    assert_eq!(parsed[2], Some(statuses[2].clone()));
    assert_eq!(parsed[3], Some(statuses[3].clone()));
    assert_eq!(parsed[5], Some(statuses[5].clone()));
    assert_eq!(
        parsed[4],
        Some(HelperStatus::Failed {
            host: "a.test".into(),
            id: "r1".into(),
            reason: "closed by viewer".into()
        })
    );
}

#[test]
fn resolve_done_status_round_trips() {
    for status in [
        HelperStatus::ResolveDone {
            id: "res-1".into(),
            gone: false,
            reason: None,
        },
        HelperStatus::ResolveDone {
            id: "res-2".into(),
            gone: true,
            reason: Some("WebView2 missing".into()),
        },
    ] {
        assert_eq!(parse_status(&format_status(&status)), Some(status));
    }
}

fn issued() -> IssuedPass {
    IssuedPass {
        user_agent: "Agent\t/1".into(),
        cookies: vec![crate::PassCookie::new(crate::CookieParts {
            name: "cf_clearance".into(),
            value: crate::CookieValue::new("secret-value"),
            domain: ".a.test".into(),
            path: "/".into(),
            secure: true,
            http_only: true,
            expires: crate::CookieExpiry::Session,
        })
        .expect("cookie")],
        headers: Vec::new(),
    }
}

#[test]
fn a_passed_status_carries_its_pass_on_one_line() {
    let status = HelperStatus::Passed {
        host: "a.test".into(),
        id: "r1".into(),
        issued: Some(issued()),
    };
    let line = format_status(&status);
    assert_eq!(line.matches('\n').count(), 1);
    assert_eq!(line.matches('\t').count(), 3);
    assert_eq!(parse_status(&line), Some(status));
}

#[test]
fn an_older_helper_s_passed_line_has_no_pass() {
    let expected = HelperStatus::Passed {
        host: "a.test".into(),
        id: "r1".into(),
        issued: None,
    };
    assert_eq!(parse_status("passed\ta.test\tr1\n"), Some(expected.clone()));
    assert_eq!(parse_status("passed\ta.test\tr1\t\n"), Some(expected));
}

#[test]
fn an_unreadable_pass_still_passes_the_check_without_the_pass() {
    let line = "passed\ta.test\tr1\t{not json secret-value";
    match classify_status_line(line) {
        StatusLine::PassUnreadable { status, reason } => {
            assert_eq!(
                status,
                HelperStatus::Passed {
                    host: "a.test".into(),
                    id: "r1".into(),
                    issued: None
                }
            );
            assert!(!reason.to_string().contains("secret-value"));
        }
        other => panic!("{other:?}"),
    }
    assert!(matches!(
        parse_status(line),
        Some(HelperStatus::Passed { issued: None, .. })
    ));
}

fn malformed_verb(line: &str) -> Option<&'static str> {
    match classify_status_line(line) {
        StatusLine::Malformed { verb } => Some(verb),
        _ => None,
    }
}

#[test]
fn a_status_word_without_host_or_id_is_malformed_never_a_log_line() {
    let lines = STATUS_VERBS
        .into_iter()
        .flat_map(|verb| [verb.to_owned(), format!("{verb}\t"), format!("{verb}\th\t")]);
    for line in lines {
        let verb = line.split('\t').next().unwrap_or_default().to_owned();
        assert_eq!(malformed_verb(&line), Some(verb.as_str()), "{line:?}");
        assert_eq!(parse_status(&line), None);
    }
}

#[test]
fn a_line_not_starting_with_a_status_word_is_the_helper_s_log() {
    for line in ["2026 INFO passed", "passedx\th\ti", ""] {
        assert!(
            matches!(classify_status_line(line), StatusLine::Log),
            "{line:?}"
        );
    }
}

#[test]
fn a_failed_status_without_a_reason_says_not_verified() {
    assert_eq!(
        parse_status("failed\th\ti"),
        Some(HelperStatus::Failed {
            host: "h".into(),
            id: "i".into(),
            reason: "not verified".into()
        })
    );
}

#[test]
fn status_log_noise_is_ignored() {
    assert_eq!(parse_status("2026-01-01 INFO something\n"), None);
    assert_eq!(parse_status("passed\t\n"), None);
}
