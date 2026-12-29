use serde_json::json;

use super::*;

const FRAME: &str = "main";

fn traffic() -> Traffic {
    Traffic::new("site.test")
}

fn hear(traffic: &mut Traffic, name: &str, event: &Value) -> Option<PageNote> {
    let now = UNIX_EPOCH + std::time::Duration::from_secs(1_000 * DAY);
    traffic.hear(&format!("Network.{name}"), event, FRAME, now)
}

fn asked(id: &str, kind: &str, frame: &str, url: &str) -> Value {
    json!({"requestId": id, "type": kind, "frameId": frame, "request": {"url": url}})
}

fn cookie(value: &str, more: &Value) -> Value {
    let mut cookie = json!({"name": "cf_clearance", "value": value, "domain": ".site.test",
        "path": "/", "secure": true, "expires": 1_365.5 * DAY as f64});
    for (key, value) in more.as_object().into_iter().flatten() {
        cookie[key] = value.clone();
    }
    json!({"blockedReasons": [], "cookie": cookie})
}

#[test]
fn the_passes_that_go_with_the_page_are_told_in_whatever_order_the_reports_come() {
    let page = asked(
        "7",
        "Document",
        FRAME,
        "https://site.test/watch?token=SECRET",
    );
    let extra = json!({"requestId": "7", "associatedCookies": [
        cookie("SECRET-1", &json!({})),
        {"blockedReasons": ["SameSiteStrict"], "cookie": {"name": "cf_clearance", "value": "SECRET-2",
            "domain": "site.test", "path": "/", "expires": -1, "partitionKey": {"topLevelSite": "x"}}},
        {"blockedReasons": [], "cookie": {"name": "account", "value": "SECRET-3"}},
    ]});
    let reports = [
        ("requestWillBeSent", &page),
        ("requestWillBeSentExtraInfo", &extra),
    ];
    for order in [[0, 1], [1, 0]] {
        let mut traffic = traffic();
        let notes: Vec<_> = order
            .into_iter()
            .filter_map(|index| hear(&mut traffic, reports[index].0, reports[index].1))
            .collect();
        let [PageNote::AskedWith(passes)] = notes.as_slice() else {
            panic!("{notes:?}");
        };
        assert_eq!(passes.len(), 2, "other cookies are nobody's business");
        assert_eq!(passes[0].held_back, None);
        assert_eq!(
            passes[0].reach.to_string(),
            "whole domain, path /, secure, 365 days left"
        );
        assert_eq!(passes[1].held_back.as_deref(), Some("SameSiteStrict"));
        assert_eq!(
            passes[1].reach.to_string(),
            "this host only, path /, partitioned"
        );
    }
}

#[test]
fn only_the_page_itself_is_asked_about_its_passes() {
    let mut traffic = traffic();
    let extra = |id: &str| json!({"requestId": id, "associatedCookies": []});
    for (id, frame, url) in [
        ("1", "inner", "https://challenges.cloudflare.com/x"),
        ("2", FRAME, "https://site.test/cdn-cgi/challenge-platform/x"),
        ("3", FRAME, "https://elsewhere.test/x"),
    ] {
        assert_eq!(
            hear(
                &mut traffic,
                "requestWillBeSent",
                &asked(id, "Document", "inner", url)
            ),
            None,
            "{frame}"
        );
        assert_eq!(
            hear(&mut traffic, "requestWillBeSentExtraInfo", &extra(id)),
            None
        );
    }
}

#[test]
fn files_of_the_check_that_did_not_load_are_named_by_their_part_and_error() {
    let mut traffic = traffic();
    let files = [
        (
            "1",
            "https://site.test/cdn-cgi/challenge-platform/SECRET",
            Some(Part::ChallengeFile),
        ),
        (
            "2",
            "https://challenges.cloudflare.com/turnstile/SECRET",
            Some(Part::Widget),
        ),
        ("3", "https://site.test/picture/SECRET", None),
        ("4", "https://other.test/cdn-cgi/SECRET", None),
    ];
    for (id, url, part) in files {
        hear(
            &mut traffic,
            "requestWillBeSent",
            &asked(id, "Script", FRAME, url),
        );
        let lost = json!({"requestId": id, "errorText": "net::ERR_TIMED_OUT\n\u{1b}[31m"});
        let note = hear(&mut traffic, "loadingFailed", &lost);
        let expected = part.map(|what| PageNote::NotLoaded {
            what,
            kind: "Script".into(),
            why: "net::ERR_TIMED_OUT31m".into(),
        });
        assert_eq!(note, expected, "{url}");
    }
    let refused = json!({"requestId": "1", "response": {"status": 500, "url": "SECRET"}});
    let note = hear(&mut traffic, "responseReceived", &refused);
    assert!(matches!(note, Some(PageNote::NotLoaded { why, .. }) if why == "status 500"));
    let fine = json!({"requestId": "1", "response": {"status": 399}});
    assert_eq!(hear(&mut traffic, "responseReceived", &fine), None);
    let left = json!({"requestId": "1", "errorText": "net::ERR_ABORTED", "canceled": true});
    assert_eq!(hear(&mut traffic, "loadingFailed", &left), None);
}

#[test]
fn a_page_never_reports_itself_as_lost() {
    let mut traffic = traffic();
    let page = asked("7", "Document", FRAME, "https://site.test/");
    hear(&mut traffic, "requestWillBeSent", &page);
    let challenge = json!({"requestId": "7", "response": {"status": 403}});
    assert_eq!(hear(&mut traffic, "responseReceived", &challenge), None);
}

#[test]
fn a_pass_that_came_is_read_from_whichever_answer_brings_it() {
    let lines = "other=SECRET; Path=/\ncf_clearance=SECRET-1; Path=/; Domain=.site.test; Secure; \
                 HttpOnly; Partitioned; Max-Age=864000";
    let event = json!({"requestId": "9", "headers": {"Set-Cookie": lines}});
    let Some(PageNote::PassCame(pass)) = hear(&mut traffic(), "responseReceivedExtraInfo", &event)
    else {
        panic!("a pass came");
    };
    assert_eq!(pass.value, CookieValue::new("SECRET-1"));
    assert_eq!(
        pass.reach.to_string(),
        "whole domain, path /, secure, partitioned, 10 days left"
    );
    for nothing in [
        "other=1",
        "cf_clearance=; Max-Age=0",
        "cf_clearance_x=1",
        "",
    ] {
        let event = json!({"headers": {"set-cookie": nothing}});
        assert_eq!(
            hear(&mut traffic(), "responseReceivedExtraInfo", &event),
            None
        );
    }
}

#[test]
fn a_reference_must_look_like_cloudflares() {
    let gate = |ray: &'static str| {
        Gate::from_headers(move |name| (name == "cf-ray").then(|| ray.to_owned())).reference
    };
    assert_eq!(
        gate("8f1a2b3c4d5e6f70-AMS"),
        Some(("8f1a2b3c4d5e6f70".into(), "AMS".into()))
    );
    for odd in [
        "",
        "SECRET",
        "8f1a2b3c4d5e6f70",
        "8f1a2b3c-ams",
        "8f1a2b3cZ-AMS",
        "1-AMS",
    ] {
        assert_eq!(gate(odd), None, "{odd}");
    }
}

#[test]
fn a_page_with_ever_more_requests_does_not_fill_the_memory() {
    let mut traffic = traffic();
    for id in 0..MAX_REQUESTS * 5 {
        let file = asked(
            &id.to_string(),
            "Script",
            FRAME,
            "https://site.test/cdn-cgi/x",
        );
        hear(&mut traffic, "requestWillBeSent", &file);
        let extra = json!({"requestId": format!("x{id}"), "associatedCookies": []});
        hear(&mut traffic, "requestWillBeSentExtraInfo", &extra);
    }
    assert!(traffic.asked.len() <= MAX_REQUESTS && traffic.passes.len() <= MAX_REQUESTS);
}

#[test]
fn text_of_a_page_or_server_is_cut_to_plain_words() {
    assert_eq!(plain("a\tb\r\nc\u{1b}\"d\u{202e}", 40), "abcd");
    assert_eq!(plain(&"x".repeat(500), 24).len(), 24);
}

#[test]
fn the_time_a_pass_has_left_is_told_in_a_fitting_unit() {
    for (secs, told) in [
        (0, "0 minutes left"),
        (30 * 60, "30 minutes left"),
        (HOUR + 60, "61 minutes left"),
        (5 * HOUR, "5 hours left"),
        (DAY + HOUR, "25 hours left"),
        (10 * DAY - 1, "9 days left"),
    ] {
        let reach = Reach {
            whole_domain: false,
            path: "/".into(),
            secure: false,
            partitioned: None,
            secs_left: Some(secs),
        };
        assert_eq!(reach.to_string(), format!("this host only, path /, {told}"));
    }
}
