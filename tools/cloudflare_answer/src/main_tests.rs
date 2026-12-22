#![allow(clippy::expect_used, clippy::indexing_slicing)] // test code: failing fast is the point

use std::path::Path;

use super::*;

fn args(list: &[&str]) -> Vec<String> {
    list.iter().map(|arg| (*arg).to_owned()).collect()
}

#[test]
fn parse_args_every_folder_returns_config() {
    let config = parse_args(args(&[
        "--exchange",
        "/w/sidecar/cloudflare",
        "--helper",
        "/t/cloudstream-verify",
        "--profile",
        "/w/browser",
        "--passes",
        "/c/passes",
    ]))
    .expect("valid");
    assert_eq!(config.exchange, Path::new("/w/sidecar/cloudflare"));
    assert_eq!(config.helper, Path::new("/t/cloudstream-verify"));
    assert_eq!(config.passes.as_deref(), Some(Path::new("/c/passes")));
}

#[test]
fn parse_args_missing_or_unknown_returns_error() {
    assert!(parse_args(args(&["--helper", "h", "--profile", "p"]))
        .expect_err("no exchange")
        .contains("--exchange"));
    assert!(parse_args(args(&["--exchange"]))
        .expect_err("no value")
        .contains("needs a value"));
    assert!(parse_args(args(&["--teleport", "x"]))
        .expect_err("unknown")
        .contains("unknown argument"));
}

#[test]
fn watch_config_starts_the_window_like_the_app() {
    let config = parse_args(args(&[
        "--exchange",
        "/w/cf",
        "--helper",
        "/t/verify",
        "--profile",
        "/w/browser",
    ]))
    .expect("valid");
    let watch = watch_config(&config);
    let helper = watch.helper.expect("a helper");
    assert_eq!(helper.program, Path::new("/t/verify"));
    assert_eq!(
        helper.args,
        ["--exchange", "/w/cf", "--profile", "/w/browser"]
    );
    assert!(
        watch.passes.is_none(),
        "no --passes: every site is checked in the window"
    );
}

#[test]
fn describe_a_site_that_asks_returns_it_to_approve() {
    let event = CloudflareEvent::NeedsPermission {
        host: "ak.test".to_owned(),
        id: "r1".to_owned(),
    };
    let (line, approve) = describe(&event);
    assert_eq!(
        line,
        json!({ "event": "asked", "host": "ak.test", "id": "r1" })
    );
    assert_eq!(
        approve,
        Some("r1"),
        "the person running the check is the viewer"
    );
}

#[test]
fn describe_outcomes_returns_lines_and_approves_nothing() {
    let passed = CloudflareEvent::Passed {
        host: "ak.test".to_owned(),
        id: "r1".to_owned(),
        too_late: false,
    };
    let failed = CloudflareEvent::Failed {
        host: "ak.test".to_owned(),
        id: "r2".to_owned(),
        reason: "the window was closed".to_owned(),
        retry: true,
    };
    assert_eq!(
        describe(&passed),
        (
            json!({ "event": "passed", "host": "ak.test", "id": "r1" }),
            None
        )
    );
    let (line, approve) = describe(&failed);
    assert_eq!(line["reason"], json!("the window was closed"));
    assert_eq!(approve, None);
    let (dismissed, _) = describe(&CloudflareEvent::Dismissed {
        id: "r3".to_owned(),
    });
    assert_eq!(dismissed, json!({ "event": "dismissed", "id": "r3" }));
}

#[test]
fn describe_progress_and_permission_events_returns_lines() {
    assert_eq!(
        describe(&CloudflareEvent::NeedsInput {
            host: "ak.test".to_owned(),
            id: "r4".to_owned(),
        }),
        (
            json!({ "event": "needs_input", "host": "ak.test", "id": "r4" }),
            None
        )
    );
    assert_eq!(
        describe(&CloudflareEvent::Verifying {
            host: "ak.test".to_owned(),
            id: "r5".to_owned(),
        }),
        (
            json!({ "event": "verifying", "host": "ak.test", "id": "r5" }),
            None
        )
    );
    assert_eq!(
        describe(&CloudflareEvent::PermissionGranted {
            host: "ak.test".to_owned(),
        }),
        (json!({ "event": "allowed", "host": "ak.test" }), None)
    );
}
