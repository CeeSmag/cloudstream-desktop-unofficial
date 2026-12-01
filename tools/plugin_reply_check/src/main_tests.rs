#![allow(clippy::expect_used, clippy::indexing_slicing)] // test code: failing fast is the point

use std::sync::Mutex;

use extension_repo::{ProbeResponse, RepoError};
use serde_json::json;

use super::*;

/// Answers every probe with a playlist, except for addresses containing "dead"; records what it
/// was asked, in order.
#[derive(Default)]
struct FakeProbe {
    asked: Mutex<Vec<String>>,
}

impl HttpProbe for FakeProbe {
    fn probe(&self, url: &str, _headers: &[(String, String)]) -> Result<ProbeResponse, RepoError> {
        self.asked.lock().expect("lock").push(url.to_owned());
        if url.contains("dead") {
            return Ok(ProbeResponse {
                status: 404,
                content_type: "text/html".to_owned(),
                head: b"<html>".to_vec(),
                total_bytes: None,
                ..ProbeResponse::default()
            });
        }
        Ok(ProbeResponse {
            status: 200,
            content_type: "application/vnd.apple.mpegurl".to_owned(),
            head: b"#EXTM3U\n".to_vec(),
            total_bytes: None,
            ..ProbeResponse::default()
        })
    }
}

fn run(lines: &str, probe: Arc<FakeProbe>) -> Vec<Value> {
    let mut output = Vec::new();
    serve(lines.as_bytes(), &mut output, probe).expect("serve");
    String::from_utf8(output)
        .expect("utf-8")
        .lines()
        .map(|line| serde_json::from_str(line).expect("each answer is JSON"))
        .collect()
}

fn link(url: &str, quality: i32) -> Value {
    json!({ "source": "Host", "name": "Host", "url": url, "quality": quality, "type": "M3U8" })
}

#[test]
fn serve_decode_requests_returns_app_reading() {
    let requests = [
        json!({ "decode": "search", "result": { "items": [], "hasNext": false } }),
        json!({ "decode": "search", "result": 5 }),
    ];
    let lines: Vec<String> = requests.iter().map(Value::to_string).collect();
    let answers = run(&lines.join("\n"), Arc::default());
    assert_eq!(answers[0], json!({ "ok": true, "summary": { "items": 0 } }));
    assert_eq!(answers[1]["ok"], json!(false));
    assert!(answers[1]["reason"]
        .as_str()
        .expect("reason")
        .contains("invalid type"));
}

fn three_links() -> Value {
    json!([
        link("https://low.example.test/a/secret-token.m3u8", 360),
        link("https://dead.example.test/b.m3u8", 1080),
        link("https://mid.example.test/c.m3u8", 720),
    ])
}

#[test]
fn serve_check_request_probes_best_links_first_returns_health() {
    let probe = Arc::new(FakeProbe::default());
    let request = json!({ "check": three_links(), "best": 2 }).to_string();
    let answer = run(&request, Arc::clone(&probe)).remove(0);
    assert_eq!(answer["ok"], json!(true));
    assert_eq!(answer["playable"], json!(3));
    let checked = answer["checked"].as_array().expect("checked");
    assert_eq!(checked.len(), 2, "only the best two are probed");
    assert_eq!(
        (
            &checked[0]["quality"],
            &checked[0]["working"],
            &checked[0]["detail"]
        ),
        (&json!(1080), &json!(false), &json!("HTTP 404"))
    );
    assert_eq!(
        (&checked[1]["quality"], &checked[1]["working"]),
        (&json!(720), &json!(true))
    );
    assert_eq!(
        probe.asked.lock().expect("lock").len(),
        2,
        "the 360p link is never asked"
    );
}

#[test]
fn serve_check_request_any_link_returns_no_stream_address() {
    let request = json!({ "check": three_links(), "best": 3 }).to_string();
    let answer = run(&request, Arc::default()).remove(0).to_string();
    for part in ["secret-token", "/b.m3u8", "/c.m3u8"] {
        assert!(!answer.contains(part), "{part} is written: {answer}");
    }
}

#[test]
fn serve_check_request_without_best_probes_three() {
    let links: Vec<Value> = (1..=5)
        .map(|n| link(&format!("https://h{n}.example.test/x.m3u8"), n * 100))
        .collect();
    let answers = run(&json!({ "check": links }).to_string(), Arc::default());
    assert_eq!(answers[0]["checked"].as_array().expect("checked").len(), 3);
}

#[test]
fn serve_unreadable_links_returns_reason() {
    let answers = run(
        &json!({ "check": [{ "quality": 1 }] }).to_string(),
        Arc::default(),
    );
    assert_eq!(answers[0]["ok"], json!(false));
    assert!(answers[0]["reason"]
        .as_str()
        .expect("reason")
        .contains("url"));
}

#[test]
fn serve_bad_lines_returns_errors_and_keeps_going() {
    let lines = "not json\n\n{\"teleport\": 1}\n{\"decode\": \"load\", \"result\": null}\n";
    let answers = run(lines, Arc::default());
    assert_eq!(answers.len(), 3, "the empty line gets no answer");
    assert_eq!(answers[0]["ok"], json!(false));
    assert!(answers[0]["reason"]
        .as_str()
        .expect("reason")
        .starts_with("not JSON"));
    assert_eq!(answers[1]["ok"], json!(false));
    assert_eq!(
        answers[2],
        json!({ "ok": true, "summary": { "found": false, "episodes": 0 } })
    );
}
