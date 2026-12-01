#![allow(clippy::expect_used, clippy::indexing_slicing)] // test code: failing fast is the point

use serde_json::json;

use super::*;

fn fixture(text: &str) -> Value {
    serde_json::from_str(text).expect("fixture is valid JSON")
}

#[test]
fn check_reply_recorded_replies_returns_summaries() {
    let providers = check_reply(
        "load_extension",
        fixture(include_str!(
            "../tests/fixtures/sidecar_replies/load_extension.json"
        )),
    )
    .expect("recorded load_extension");
    assert_eq!(providers, json!({ "providers": 1, "mainPageEntries": 3 }));

    let search = check_reply(
        "search",
        fixture(include_str!(
            "../tests/fixtures/sidecar_replies/search.json"
        )),
    )
    .expect("recorded search");
    assert!(search["items"].as_u64().expect("count") > 0);

    let home = check_reply(
        "main_page",
        fixture(include_str!(
            "../tests/fixtures/sidecar_replies/main_page.json"
        )),
    )
    .expect("recorded main_page");
    assert!(home["rows"].as_u64().expect("rows") > 0);

    let series = check_reply(
        "load",
        fixture(include_str!(
            "../tests/fixtures/sidecar_replies/load_series.json"
        )),
    )
    .expect("recorded load");
    assert_eq!(series["found"], json!(true));
    assert!(series["episodes"].as_u64().expect("episodes") > 0);
}

#[test]
fn check_reply_load_names_what_the_app_would_play() {
    let series = check_reply(
        "load",
        fixture(include_str!(
            "../tests/fixtures/sidecar_replies/load_series.json"
        )),
    )
    .expect("recorded series");
    assert!(
        series["playData"]
            .as_str()
            .expect("play data")
            .contains("\"episode\":1"),
        "the first episode of the first group: {series}"
    );
    let dubbed_first = check_reply(
        "load",
        json!({ "name": "A", "url": "https://site.test/a", "apiName": "P", "episodes": {
            "Dubbed": [{ "data": "dub-1" }], "Subbed": [{ "data": "sub-1" }]
        }}),
    )
    .expect("anime");
    assert_eq!(
        dubbed_first["playData"],
        json!("sub-1"),
        "the page opens on the Sub group by default, wherever the provider lists it"
    );
    let film = check_reply(
        "load",
        json!({ "name": "F", "url": "https://site.test/f", "apiName": "P", "dataUrl": "payload" }),
    )
    .expect("film");
    assert_eq!(film["playData"], json!("payload"));
    let page_only = check_reply(
        "load",
        json!({ "name": "F", "url": "https://site.test/f", "apiName": "P" }),
    )
    .expect("film without dataUrl");
    assert_eq!(page_only["playData"], json!("https://site.test/f"));
}

#[test]
fn check_reply_every_recorded_poll_returns_done_flag() {
    let polls: Vec<Value> = serde_json::from_str(include_str!(
        "../tests/fixtures/sidecar_replies/poll_link_search.json"
    ))
    .expect("a list of polls");
    assert!(!polls.is_empty());
    for poll in polls {
        let summary = check_reply("poll_link_search", poll).expect("recorded poll");
        assert!(summary["done"].is_boolean());
    }
}

#[test]
fn check_reply_null_answers_returns_empty_summaries() {
    assert_eq!(
        check_reply("main_page", Value::Null),
        Ok(json!({ "rows": 0, "items": 0 }))
    );
    assert_eq!(
        check_reply("load", Value::Null),
        Ok(json!({ "found": false, "episodes": 0 }))
    );
    assert_eq!(
        check_reply("start_link_search", json!("id-1")),
        Ok(json!({}))
    );
}

#[test]
fn check_reply_unreadable_reply_returns_decode_reason() {
    for method in [
        "load_extension",
        "search",
        "load",
        "load_links",
        "extract",
        "start_link_search",
        "poll_link_search",
        "take_added_repositories",
    ] {
        let reason = check_reply(method, json!(5)).expect_err(method);
        assert!(!reason.is_empty(), "{method} says why");
    }
    let reason =
        check_reply("main_page", json!({ "items": [{ "name": 1 }] })).expect_err("bad row");
    assert!(reason.contains("invalid type"), "{reason}");
}

#[test]
fn check_reply_unknown_method_returns_error() {
    assert_eq!(
        check_reply("teleport", Value::Null),
        Err("unknown method teleport".to_owned())
    );
}
