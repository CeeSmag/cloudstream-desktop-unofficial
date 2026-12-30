//! The fetcher against a server on this computer: redirects, limits, sizes, and what it refuses.

use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};

use super::*;

/// Answers one request after the other with `replies`; returns its address and what was asked.
fn serve(replies: Vec<String>) -> (String, Arc<Mutex<Vec<String>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let base = format!("http://{}", listener.local_addr().expect("address"));
    let asked = Arc::new(Mutex::new(Vec::new()));
    let seen = Arc::clone(&asked);
    std::thread::spawn(move || {
        for reply in replies {
            let Ok((stream, _)) = listener.accept() else {
                return;
            };
            let mut reader = BufReader::new(stream);
            let mut request = String::new();
            while reader.read_line(&mut request).is_ok_and(|read| read > 2) {}
            seen.lock().expect("seen").push(request);
            let _ = reader.get_mut().write_all(reply.as_bytes());
        }
    });
    (base, asked)
}

fn reply(head: &str, body: &str) -> String {
    let length = body.len();
    format!("HTTP/1.1 {head}\r\nContent-Length: {length}\r\nConnection: close\r\n\r\n{body}")
}

/// A fetcher that may ask this computer, for the tests' server.
fn local() -> UreqSiteFetcher {
    UreqSiteFetcher {
        agent: configuration().into(),
        allow: |address| address.starts_with("http://127.0.0.1:"),
    }
}

#[test]
fn get_body_status_and_allowance_come_back() {
    let head = "200 OK\r\nratelimit-remaining: 7\r\nratelimit-reset: 60";
    let (base, asked) = serve(vec![reply(head, "hello")]);
    let answer = local()
        .get(&format!("{base}/v1/x"), 100)
        .expect("an answer");
    assert_eq!(
        (answer.status, answer.body.as_slice()),
        (200, &b"hello"[..])
    );
    assert_eq!(answer.allowance.remaining, Some(7));
    assert_eq!(answer.allowance.reset_s, Some(60));
    let asked = asked.lock().expect("asked").join("");
    assert!(
        asked.to_lowercase().contains("user-agent: cloudstream-rs"),
        "{asked}"
    );
    assert!(!asked.to_lowercase().contains("cookie"), "{asked}");
}

#[test]
fn get_a_refusal_is_an_answer_with_its_waiting_time() {
    let (base, _) = serve(vec![reply(
        "429 Too Many Requests\r\nretry-after: 90",
        "{}",
    )]);
    let answer = local()
        .get(&format!("{base}/v1/x"), 100)
        .expect("an answer");
    assert_eq!(
        (answer.status, answer.allowance.retry_after_s),
        (429, Some(90))
    );
}

#[test]
fn get_redirects_are_followed_a_few_times() {
    let on = |to: &str| reply(&format!("302 Found\r\nLocation: {to}"), "");
    let (base, asked) = serve(vec![on("/second"), on("/third"), reply("200 OK", "there")]);
    let answer = local()
        .get(&format!("{base}/first"), 100)
        .expect("an answer");
    assert_eq!(answer.body, b"there");
    assert_eq!(asked.lock().expect("asked").len(), 3);

    let (base, asked) = serve(vec![on("/a"); 9]);
    let refused = local().get(&format!("{base}/first"), 100);
    assert!(
        matches!(refused, Err(SiteError::Forbidden { .. })),
        "{refused:?}"
    );
    assert_eq!(asked.lock().expect("asked").len(), MAX_REDIRECTS + 1);
}

#[test]
fn get_a_redirect_to_another_kind_of_address_is_refused_before_asking() {
    for to in [
        "http://127.0.0.2/x",
        "file:///etc/passwd",
        "https://192.168.0.1/",
        "relative",
        "",
    ] {
        let (base, asked) = serve(vec![reply(&format!("302 Found\r\nLocation: {to}"), "")]);
        let refused = local().get(&format!("{base}/get/x"), 100);
        assert!(
            matches!(refused, Err(SiteError::Forbidden { .. })),
            "{to}: {refused:?}"
        );
        assert_eq!(asked.lock().expect("asked").len(), 1);
    }
}

#[test]
fn get_too_large_an_answer_is_refused() {
    let (base, _) = serve(vec![
        reply("200 OK", &"x".repeat(101)),
        reply("200 OK", &"x".repeat(100)),
    ]);
    let address = format!("{base}/v1/x");
    assert!(matches!(
        local().get(&address, 100),
        Err(SiteError::Unreadable { .. })
    ));
    assert_eq!(
        local().get(&address, 100).map(|answer| answer.body.len()),
        Ok(100)
    );
}

#[test]
fn get_the_real_fetcher_never_reaches_this_computer() {
    let (base, asked) = serve(vec![reply("200 OK", "secret")]);
    let https = base.replace("http://", "https://");
    for address in [
        base.as_str(),
        https.as_str(),
        "https://localhost/",
        "http://sub.test/",
    ] {
        let refused = UreqSiteFetcher::default().get(address, 100);
        assert!(
            matches!(refused, Err(SiteError::Forbidden { .. })),
            "{address}: {refused:?}"
        );
    }
    // A public name that leads home: refused where names are looked up.
    let uri: ureq::http::Uri = "https://localhost/".parse().expect("an address");
    let never = NextTimeout {
        after: ureq::unversioned::transport::time::Duration::NotHappening,
        reason: ureq::Timeout::Global,
        ..NextTimeout::default()
    };
    let looked_up = PublicOnly::default().resolve(&uri, &configuration(), never);
    assert!(matches!(looked_up, Err(ureq::Error::HostNotFound)));
    assert!(asked.lock().expect("asked").is_empty());
}

#[test]
fn network_errors_do_not_carry_the_address() {
    let SiteError::Network { reason } = network("cannot reach https://sub.test/get/abc now") else {
        panic!("a network error");
    };
    assert_eq!(reason, "cannot reach now");
}
