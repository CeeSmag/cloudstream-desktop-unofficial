use cloudflare_bridge::{CookieExpiry, CookieParts, CookieValue};

use super::*;

const TARGET: &str = "https://source.test/watch/title?ticket=one";

fn response(url: &str, status: u16, challenge: bool) -> MainResponse {
    MainResponse {
        url: Url::parse(url).expect("fixture URL"),
        status,
        challenge,
        body: BodyKind::Html,
        attachment: false,
        redirect: None,
    }
}

fn clearance(value: &str) -> Cookies {
    vec![cookie("cf_clearance", value, ".source.test")]
}

fn cookie(name: &str, value: &str, domain: &str) -> PassCookie {
    PassCookie::new(CookieParts {
        name: name.into(),
        value: CookieValue::new(value),
        domain: domain.into(),
        path: "/".into(),
        secure: true,
        http_only: true,
        expires: CookieExpiry::Session,
    })
    .expect("fixture cookie")
}

#[test]
fn passage_redirect_keeps_origin_cookie_before_the_destination_replaces_it() {
    let mut check = Verification::new(Url::parse(TARGET).unwrap(), clearance("old"));
    let challenge = DocumentId(1);
    let redirect = DocumentId(2);
    check.start(challenge);
    assert_eq!(check.next_document(), None);
    check.response(challenge, &response(TARGET, 403, true), clearance("old"));
    assert_eq!(check.visible_document(), None);
    assert_eq!(check.next_document(), Some(challenge));
    check.commit(challenge);
    assert_eq!(check.visible_document(), Some(challenge));
    assert_eq!(check.next_document(), None, "it is there");
    check.start(redirect);
    assert_eq!(check.visible_document(), None);
    let mut hop = response(TARGET, 302, false);
    hop.redirect = Some(Url::parse("https://landing.test/file").unwrap());
    assert_eq!(
        check.response(redirect, &hop, clearance("new")),
        Decision::Passed(clearance("new"))
    );
}

#[test]
fn a_page_that_may_not_be_seen_does_not_shine_through_while_the_next_one_comes() {
    let mut check = Verification::new(Url::parse(TARGET).unwrap(), Vec::new());
    let (elsewhere, never_loaded, challenge) = (DocumentId(1), DocumentId(2), DocumentId(3));
    // The gate of another page of the site is not the check that was asked for.
    check.start(elsewhere);
    let other = response("https://source.test/other", 403, true);
    assert_eq!(
        check.response(elsewhere, &other, Vec::new()),
        Decision::Wait
    );
    check.commit(elsewhere);
    assert_eq!(check.visible_document(), None);

    check.start(never_loaded);
    check.start(challenge);
    check.response(challenge, &response(TARGET, 403, true), Vec::new());
    assert_eq!(check.next_document(), None, "the other page is there");
    check.commit(challenge);
    assert_eq!(check.visible_document(), Some(challenge));

    let next = DocumentId(4);
    check.start(next);
    check.response(next, &response(TARGET, 403, true), Vec::new());
    assert_eq!(check.next_document(), Some(next), "after a check's page");
}

#[test]
fn navigation_stale_events_cannot_reveal_or_complete_a_replacement_document() {
    let mut check = Verification::new(Url::parse(TARGET).unwrap(), Vec::new());
    let previous = DocumentId(10);
    let current = DocumentId(11);
    check.start(previous);
    check.start(current);
    check.commit(previous);
    assert_eq!(
        check.response(previous, &response(TARGET, 200, false), clearance("new")),
        Decision::Wait
    );
    check.response(previous, &response(TARGET, 403, true), clearance("old"));
    assert_eq!(check.visible_document(), None);
}

#[test]
fn passage_rejects_a_stale_cookie_after_the_browser_was_challenged() {
    let mut check = Verification::new(Url::parse(TARGET).unwrap(), clearance("old"));
    let id = DocumentId(1);
    check.start(id);
    check.response(id, &response(TARGET, 403, true), clearance("old"));
    assert_eq!(
        check.response(id, &response(TARGET, 200, false), clearance("old")),
        Decision::Unconfirmed
    );
    let mut redirect = response(TARGET, 302, false);
    redirect.redirect = Some(Url::parse("https://landing.test/file").unwrap());
    assert_eq!(
        check.response(id, &redirect, clearance("old")),
        Decision::Unconfirmed
    );
}

#[test]
fn passage_rejects_unrelated_redirect_and_allows_same_origin_completion() {
    let mut check = Verification::new(Url::parse(TARGET).unwrap(), Vec::new());
    let id = DocumentId(1);
    check.start(id);
    assert_eq!(
        check.response(
            id,
            &response("https://other.test/watch/title?ticket=one", 200, false),
            clearance("new")
        ),
        Decision::Unconfirmed
    );
    assert_eq!(
        check.response(id, &response(TARGET, 200, false), clearance("new")),
        Decision::Passed(clearance("new"))
    );
}

#[test]
fn the_same_clearance_under_another_domain_is_still_the_stale_one() {
    let mut check = Verification::new(Url::parse(TARGET).unwrap(), clearance("old"));
    let id = DocumentId(1);
    check.start(id);
    check.response(id, &response(TARGET, 403, true), Vec::new());
    let moved = vec![cookie("cf_clearance", "old", "source.test")];
    assert_eq!(
        check.response(id, &response(TARGET, 200, false), moved),
        Decision::Unconfirmed,
        "the site sees name and value; attributes do not make an old pass new"
    );
}

#[test]
fn only_a_non_empty_clearance_cookie_is_a_passage() {
    let target = Url::parse(TARGET).unwrap();
    for cookies in [
        vec![cookie("cf_clearance", "", ".source.test")],
        vec![cookie("__cf_bm", "x", ".source.test")],
    ] {
        let mut check = Verification::new(target.clone(), Vec::new());
        let id = DocumentId(1);
        check.start(id);
        check.response(id, &response(TARGET, 403, true), Vec::new());
        assert_eq!(
            check.response(id, &response(TARGET, 200, false), cookies),
            Decision::Unconfirmed
        );
    }
}

#[test]
fn a_browser_that_is_never_challenged_is_clear_and_hands_over_no_cookies() {
    let mut check = Verification::new(Url::parse(TARGET).unwrap(), Vec::new());
    let id = DocumentId(1);
    check.start(id);
    assert_eq!(
        check.response(id, &response(TARGET, 200, false), Vec::new()),
        Decision::BrowserClear
    );
}

#[test]
fn a_clean_load_that_holds_a_clearance_cookie_still_hands_the_cookie_over() {
    let mut check = Verification::new(Url::parse(TARGET).unwrap(), Vec::new());
    let id = DocumentId(1);
    check.start(id);
    assert_eq!(
        check.response(id, &response(TARGET, 200, false), clearance("kept")),
        Decision::Passed(clearance("kept"))
    );
}

#[test]
fn clear_needs_the_same_origin_a_success_status_and_a_document_not_a_download() {
    let target = Url::parse(TARGET).unwrap();
    let verdict = |reply: MainResponse| {
        let mut check = Verification::new(target.clone(), Vec::new());
        let id = DocumentId(1);
        check.start(id);
        check.response(id, &reply, Vec::new())
    };
    assert_eq!(
        verdict(response(
            "https://other.test/watch/title?ticket=one",
            200,
            false
        )),
        Decision::Unconfirmed
    );
    assert_eq!(
        verdict(response(TARGET, 403, false)),
        Decision::Unconfirmed,
        "a block is not a passage"
    );
    assert_eq!(
        verdict(response(TARGET, 429, false)),
        Decision::Unconfirmed,
        "nor a rate limit"
    );
    assert_eq!(verdict(response(TARGET, 503, false)), Decision::Unconfirmed);
    let mut download = response(TARGET, 200, false);
    download.attachment = true;
    assert_eq!(verdict(download), Decision::Unconfirmed);
    let mut hop = response(TARGET, 301, false);
    hop.redirect = Some(Url::parse("https://source.test/watch/other").unwrap());
    assert_eq!(
        verdict(hop),
        Decision::Wait,
        "a same-origin hop is still in progress"
    );
}

#[test]
fn a_challenge_followed_by_no_cookie_is_never_clear() {
    let mut check = Verification::new(Url::parse(TARGET).unwrap(), Vec::new());
    let id = DocumentId(1);
    check.start(id);
    check.response(id, &response(TARGET, 403, true), Vec::new());
    assert_eq!(
        check.response(id, &response(TARGET, 200, false), Vec::new()),
        Decision::Unconfirmed,
        "the site did challenge the browser, so a missing cookie proves nothing"
    );
}

#[test]
fn a_site_that_answers_not_found_after_the_check_is_passed_not_failed() {
    let mut check = Verification::new(Url::parse(TARGET).unwrap(), Vec::new());
    let (challenge, answer) = (DocumentId(1), DocumentId(2));
    check.start(challenge);
    check.response(challenge, &response(TARGET, 403, true), Vec::new());
    check.start(answer);
    assert_eq!(
        check.response(answer, &response(TARGET, 404, false), clearance("fresh")),
        Decision::Passed(clearance("fresh")),
        "the gate was passed; the page itself does not exist"
    );
}

#[test]
fn a_retry_of_a_page_that_does_not_exist_still_hands_over_the_clearance_it_holds() {
    let mut check = Verification::new(Url::parse(TARGET).unwrap(), clearance("held"));
    let id = DocumentId(1);
    check.start(id);
    assert_eq!(
        check.response(id, &response(TARGET, 404, false), clearance("held")),
        Decision::Passed(clearance("held"))
    );
}

#[test]
fn a_page_that_does_not_exist_on_a_site_that_never_challenges_the_browser_is_clear() {
    for status in [404, 410, 500] {
        let mut check = Verification::new(Url::parse(TARGET).unwrap(), Vec::new());
        let id = DocumentId(1);
        check.start(id);
        assert_eq!(
            check.response(id, &response(TARGET, status, false), Vec::new()),
            Decision::BrowserClear,
            "status {status}: the site answered, the browser is not challenged"
        );
    }
}

fn headers<'a>(pairs: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Option<String> + 'a {
    move |name| {
        pairs
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| (*value).to_owned())
    }
}

#[test]
fn a_main_response_reads_the_challenge_type_and_download_headers() {
    let url = Url::parse(TARGET).unwrap();
    let read =
        |pairs: &[(&str, &str)]| MainResponse::from_headers(url.clone(), 403, headers(pairs));
    let interstitial = read(&[
        ("cf-mitigated", " Challenge "),
        ("content-type", "TEXT/HTML; charset=utf-8"),
    ]);
    assert!(
        interstitial.challenge && interstitial.body == BodyKind::Html && !interstitial.attachment
    );
    assert!(interstitial.is_interstitial());
    let block = read(&[("cf-mitigated", "block"), ("content-type", "text/html")]);
    assert!(!block.challenge && !block.is_interstitial());
    let json = read(&[
        ("cf-mitigated", "challenge"),
        ("content-type", "application/json"),
    ]);
    assert!(json.challenge && json.body == BodyKind::Structured && !json.is_interstitial());
    let download = read(&[
        ("cf-mitigated", "challenge"),
        ("content-type", "text/html"),
        ("content-disposition", "Attachment; filename=x.html"),
    ]);
    assert!(download.attachment && !download.is_interstitial());
    let inline = read(&[("content-disposition", "inline")]);
    assert!(!inline.attachment && !inline.challenge && inline.body == BodyKind::Undeclared);
}

#[test]
fn matches_target_needs_the_same_page_and_its_query_but_ignores_challenge_tokens() {
    let target = Url::parse(TARGET).unwrap();
    let same = |text: &str| matches_target(&target, &Url::parse(text).unwrap());
    assert!(same("https://source.test/watch/title?ticket=one"));
    assert!(same(
        "https://source.test/watch/title?ticket=one&__cf_chl_tk=abc"
    ));
    assert!(same("https://source.test/watch/title?extra=1&ticket=one"));
    assert!(
        !same("https://other.test/watch/title?ticket=one"),
        "another origin"
    );
    assert!(
        !same("https://source.test/watch/other?ticket=one"),
        "another page"
    );
    assert!(
        !same("https://source.test/watch/title?ticket=two"),
        "another query"
    );
    assert!(
        !same("https://source.test/watch/title"),
        "the query is lost"
    );
    let challenged = Url::parse("https://source.test/p?__cf_chl_rt=1").unwrap();
    assert!(matches_target(
        &challenged,
        &Url::parse("https://source.test/p").unwrap()
    ));
}

#[test]
fn an_unchallenged_cross_origin_http_redirect_returns_its_status_and_location() {
    let target = Url::parse(TARGET).unwrap();
    for (status, dest) in [
        (301, "https://moviesitef.garden/watch/title?ticket=one"),
        (302, "http://moved.test/watch"),
        (303, "https://moved.test/see-other"),
        (307, "https://moved.test/temp"),
        (308, "https://moved.test/perm"),
    ] {
        let mut check = Verification::new(target.clone(), Vec::new());
        let id = DocumentId(1);
        check.start(id);
        let mut reply = response(TARGET, status, false);
        reply.redirect = Some(Url::parse(dest).unwrap());
        assert_eq!(
            check.response(id, &reply, Vec::new()),
            Decision::Redirect {
                status,
                location: Url::parse(dest).unwrap(),
            },
            "status {status} -> {dest}"
        );
    }
}

#[test]
fn an_unchallenged_cross_origin_redirect_works_after_a_same_origin_hop() {
    let mut check = Verification::new(Url::parse(TARGET).unwrap(), Vec::new());
    let id = DocumentId(1);
    check.start(id);
    let mut first = response(TARGET, 302, false);
    first.redirect = Some(Url::parse("https://source.test/canonical").unwrap());
    assert_eq!(check.response(id, &first, Vec::new()), Decision::Wait);
    let mut second = response("https://source.test/canonical", 301, false);
    let dest = Url::parse("https://moved.test/canonical").unwrap();
    second.redirect = Some(dest.clone());
    assert_eq!(
        check.response(id, &second, Vec::new()),
        Decision::Redirect {
            status: 301,
            location: dest,
        }
    );
}

#[test]
fn an_unchallenged_redirect_holding_a_clearance_cookie_still_passes_the_cookie() {
    let mut check = Verification::new(Url::parse(TARGET).unwrap(), Vec::new());
    let id = DocumentId(1);
    check.start(id);
    let mut reply = response(TARGET, 301, false);
    reply.redirect = Some(Url::parse("https://moved.test/").unwrap());
    assert_eq!(
        check.response(id, &reply, clearance("held")),
        Decision::Passed(clearance("held"))
    );
}

#[test]
fn redirect_refuses_non_redirect_codes_and_unsafe_targets() {
    let target = Url::parse(TARGET).unwrap();
    let check_reply = |status: u16, dest: &str| {
        let mut check = Verification::new(target.clone(), Vec::new());
        let id = DocumentId(1);
        check.start(id);
        let mut reply = response(TARGET, status, false);
        reply.redirect = Some(Url::parse(dest).unwrap());
        check.response(id, &reply, Vec::new())
    };
    for status in [300, 304] {
        assert_eq!(
            check_reply(status, "https://moved.test/"),
            Decision::Unconfirmed,
            "status {status} is not an HTTP redirect"
        );
    }
    for unsafe_dest in [
        "file:///etc/passwd",
        "ftp://moved.test/file",
        "https://user@moved.test/",
        "https://:secret@moved.test/",
    ] {
        assert_eq!(
            check_reply(301, unsafe_dest),
            Decision::Unconfirmed,
            "unsafe destination {unsafe_dest}"
        );
    }
}

#[test]
fn redirect_refuses_downloads_challenges_and_post_challenge_hops_without_a_fresh_cookie() {
    let target = Url::parse(TARGET).unwrap();
    let with_dest = |status: u16| {
        let mut reply = response(TARGET, status, false);
        reply.redirect = Some(Url::parse("https://moved.test/").unwrap());
        reply
    };
    let mut download = with_dest(301);
    download.attachment = true;
    let mut check = Verification::new(target.clone(), Vec::new());
    check.start(DocumentId(1));
    assert_eq!(
        check.response(DocumentId(1), &download, Vec::new()),
        Decision::Unconfirmed
    );
    let mut challenged = with_dest(302);
    challenged.challenge = true;
    challenged.body = BodyKind::Undeclared;
    assert_eq!(
        check.response(DocumentId(1), &challenged, Vec::new()),
        Decision::Unconfirmed
    );
    let mut after_challenge = Verification::new(target, Vec::new());
    after_challenge.start(DocumentId(1));
    after_challenge.response(DocumentId(1), &response(TARGET, 403, true), Vec::new());
    assert_eq!(
        after_challenge.response(DocumentId(1), &with_dest(301), Vec::new()),
        Decision::Unconfirmed,
        "a redirect after a challenge without a fresh cookie proves nothing"
    );
}

#[test]
fn pre_challenge_same_origin_redirect_still_reveals_and_passes_the_destination_challenge() {
    let mut check = Verification::new(Url::parse(TARGET).unwrap(), clearance("old"));
    let first = DocumentId(1);
    let passed = DocumentId(2);
    check.start(first);
    let mut hop = response(TARGET, 301, false);
    hop.redirect = Some(Url::parse("https://source.test/watch/title/?ticket=one").unwrap());
    assert_eq!(check.response(first, &hop, Vec::new()), Decision::Wait);
    assert_eq!(
        check.response(
            first,
            &response("https://source.test/watch/title/?ticket=one", 403, true),
            Vec::new()
        ),
        Decision::Wait
    );
    check.commit(first);
    assert_eq!(
        check.visible_document(),
        Some(first),
        "interstitial on the same-origin redirect destination must be revealable"
    );
    check.start(passed);
    assert_eq!(
        check.response(
            passed,
            &response("https://source.test/watch/title/?ticket=one", 200, false),
            clearance("new")
        ),
        Decision::Passed(clearance("new"))
    );
}

#[test]
fn post_challenge_same_origin_normalization_passes_only_with_a_fresh_clearance() {
    let mut check = Verification::new(Url::parse(TARGET).unwrap(), clearance("old"));
    let challenge = DocumentId(1);
    let landed = DocumentId(2);
    check.start(challenge);
    assert_eq!(
        check.response(challenge, &response(TARGET, 403, true), Vec::new()),
        Decision::Wait
    );
    check.start(landed);
    assert_eq!(
        check.response(
            landed,
            &response("https://source.test/en/watch/title/", 200, false),
            clearance("old")
        ),
        Decision::Unconfirmed,
        "stale clearance must still fail on a normalized same-origin path"
    );
    assert_eq!(
        check.response(
            landed,
            &response("https://source.test/en/watch/title/", 200, false),
            clearance("fresh")
        ),
        Decision::Passed(clearance("fresh")),
        "fresh clearance after challenge must pass on a normalized same-origin path"
    );
}

fn assert_hop_not_followed(first: MainResponse, why: &str) {
    let target = Url::parse(TARGET).unwrap();
    let mut check = Verification::new(target, Vec::new());
    check.start(DocumentId(1));
    assert_eq!(
        check.response(DocumentId(1), &first, Vec::new()),
        Decision::Wait
    );
    assert_eq!(
        check.response(
            DocumentId(1),
            &response("https://source.test/other", 403, true),
            Vec::new()
        ),
        Decision::Wait
    );
    check.commit(DocumentId(1));
    assert_eq!(check.visible_document(), None, "{why}");
}

#[test]
fn follow_same_origin_hop_ignores_challenged_non_redirect_and_unrelated_responses() {
    let dest = Some(Url::parse("https://source.test/other").unwrap());

    let mut cf_redir = response(TARGET, 302, true);
    cf_redir.body = BodyKind::Undeclared;
    cf_redir.redirect = dest.clone();
    assert_hop_not_followed(cf_redir, "challenged redirect must not advance target");

    let mut not_modified = response(TARGET, 304, false);
    not_modified.redirect = dest.clone();
    assert_hop_not_followed(not_modified, "304 must not advance target");

    let mut stray = response("https://source.test/unrelated", 301, false);
    stray.redirect = dest;
    assert_hop_not_followed(stray, "unrelated-path redirect must not advance target");
}

#[test]
fn should_read_cookies_only_for_answers_of_the_same_origin() {
    let target = Url::parse(TARGET).unwrap();
    assert!(should_read_cookies(
        &target,
        &response("https://source.test/other/path", 200, false)
    ));
    assert!(
        should_read_cookies(&target, &response(TARGET, 403, true)),
        "which passes did it not take?"
    );
    assert!(!should_read_cookies(
        &target,
        &response("https://other.test/watch/title?ticket=one", 200, false)
    ));
}

/// A fresh check of `reply` with no challenge seen and no cookies.
fn first_verdict(reply: &MainResponse) -> Decision {
    let mut check = Verification::new(Url::parse(TARGET).unwrap(), Vec::new());
    let id = DocumentId(1);
    check.start(id);
    check.response(id, reply, Vec::new())
}

fn typed(status: u16, content_type: Option<&str>) -> MainResponse {
    let url = Url::parse(TARGET).unwrap();
    MainResponse::from_headers(url, status, |name| {
        name.eq_ignore_ascii_case("content-type")
            .then(|| content_type.map(str::to_owned))
            .flatten()
    })
}

#[test]
fn a_site_api_that_refuses_the_browser_without_its_headers_is_clear() {
    for status in [403, 429, 503] {
        assert_eq!(
            first_verdict(&typed(status, Some("application/json; charset=UTF-8"))),
            Decision::BrowserClear,
            "status {status} with a JSON body: the site refused a request without its headers; \
             Cloudflare's gate does not stand in front of the browser"
        );
    }
}

#[test]
fn a_gate_status_that_could_be_cloudflare_stays_unconfirmed() {
    for status in [403, 429, 503] {
        for content_type in [Some("text/html"), Some("text/plain; charset=UTF-8"), None] {
            assert_eq!(
                first_verdict(&typed(status, content_type)),
                Decision::Unconfirmed,
                "status {status} as {content_type:?}: Cloudflare's own block, rate limit or error page \
                 looks like this, so it is not evidence that the browser is through"
            );
        }
    }
}

#[test]
fn a_passed_challenge_followed_by_the_sites_own_refusal_is_passed() {
    let refusal = typed(403, Some("application/json"));
    let verdict = |baseline: Cookies, after: Cookies| {
        let mut check = Verification::new(Url::parse(TARGET).unwrap(), baseline);
        let (challenge, answer) = (DocumentId(1), DocumentId(2));
        check.start(challenge);
        check.response(challenge, &response(TARGET, 403, true), Vec::new());
        check.start(answer);
        check.response(answer, &refusal, after)
    };
    assert_eq!(
        verdict(Vec::new(), clearance("fresh")),
        Decision::Passed(clearance("fresh")),
        "the gate was passed; the site's API itself refuses a request without its headers"
    );
    assert_eq!(
        verdict(clearance("stale"), clearance("stale")),
        Decision::Unconfirmed,
        "a cookie the browser already held proves nothing after a challenge"
    );
    assert_eq!(verdict(Vec::new(), Vec::new()), Decision::Unconfirmed);
}

/// An old pass can lie beside the new one. Only the one the site took is of use to the plugin.
#[test]
fn passes_from_before_the_check_are_not_handed_over_with_the_new_one() {
    let mut check = Verification::new(Url::parse(TARGET).unwrap(), clearance("stale"));
    let (challenge, answer) = (DocumentId(1), DocumentId(2));
    check.start(challenge);
    let page = response(TARGET, 403, true);
    check.response(challenge, &page, clearance("stale"));
    check.start(answer);
    let both = [clearance("stale"), clearance("fresh")].concat();
    let verdict = check.response(answer, &response(TARGET, 200, false), both);
    assert_eq!(verdict, Decision::Passed(clearance("fresh")));
}

/// A check's own first try brings a pass that the site may not take. It is no sign that the viewer's
/// answer, which came later, brought one.
#[test]
fn a_pass_counts_as_untried_only_until_the_site_challenges_it() {
    let mut check = Verification::new(Url::parse(TARGET).unwrap(), clearance("stale"));
    let page = response(TARGET, 403, true);
    check.start(DocumentId(1));
    check.response(DocumentId(1), &page, clearance("stale"));
    assert!(!check.has_untried_pass(&clearance("stale")));
    let early = [clearance("stale"), clearance("early")].concat();
    assert!(check.has_untried_pass(&early), "it came with this page");
    check.start(DocumentId(2));
    check.response(DocumentId(2), &page, early.clone());
    assert!(!check.has_untried_pass(&early), "nothing new since");
    let later = [early, clearance("late")].concat();
    assert!(check.has_untried_pass(&later));
    check.start(DocumentId(3));
    let site = response(TARGET, 200, false);
    let verdict = check.response(DocumentId(3), &site, later);
    let brought = [clearance("early"), clearance("late")].concat();
    assert_eq!(verdict, Decision::Passed(brought));
}

#[test]
fn a_challenge_header_always_wins_over_the_body_kind() {
    let url = Url::parse(TARGET).unwrap();
    let challenged_json = MainResponse::from_headers(
        url,
        403,
        headers(&[
            ("cf-mitigated", "challenge"),
            ("content-type", "application/json"),
        ]),
    );
    assert!(!challenged_json.site_answered());
    assert_ne!(first_verdict(&challenged_json), Decision::BrowserClear);
}

#[test]
fn a_main_response_reads_what_kind_of_body_it_declares() {
    let kind = |content_type: Option<&str>| typed(200, content_type).body;
    assert_eq!(
        kind(Some("application/json; charset=UTF-8")),
        BodyKind::Structured
    );
    assert_eq!(kind(Some("application/xml")), BodyKind::Structured);
    assert_eq!(kind(Some(" TEXT/HTML ")), BodyKind::Html);
    assert_eq!(kind(Some("Text/Plain;charset=utf-8")), BodyKind::PlainText);
    assert_eq!(kind(Some("")), BodyKind::Undeclared);
    assert_eq!(kind(Some(" ; charset=utf-8")), BodyKind::Undeclared);
    assert_eq!(kind(None), BodyKind::Undeclared);
}
