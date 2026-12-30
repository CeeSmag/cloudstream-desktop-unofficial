use cloudflare_bridge::{CookieParts, IdentityHeaders};
use log_capture::captured;
use tracing::Level;
use url::Url;

use super::*;
use crate::page_notes::Part;
use crate::verification::DocumentId;

const SECRETS: [&str; 5] = [
    "SECRET-OLD",
    "SECRET-NEW",
    "SECRET-PATH",
    "SECRET-AGENT",
    "SECRET-X",
];

fn secret_pass(value: &str) -> PassCookie {
    PassCookie::new(CookieParts {
        name: CLEARANCE_COOKIE.into(),
        value: CookieValue::new(value),
        domain: ".site.test".into(),
        path: "/".into(),
        secure: true,
        http_only: true,
        expires: CookieExpiry::Session,
    })
    .expect("cookie")
}

fn seen(value: &str) -> PassSeen {
    PassSeen {
        value: CookieValue::new(value),
        reach: cookie_reach(&secret_pass(value)),
        held_back: None,
    }
}

fn answer(status: u16, challenged: bool) -> ObservedResponse {
    let url = Url::parse("https://site.test/SECRET-PATH?__cf_chl_tk=SECRET-X").expect("url");
    let response = MainResponse::from_headers(url, status, |name| match name {
        "cf-mitigated" => challenged.then(|| "challenge".to_owned()),
        "content-type" => Some("text/html".to_owned()),
        "location" => Some("https://next.test/SECRET-PATH".to_owned()),
        _ => None,
    });
    ObservedResponse {
        document: DocumentId(1),
        response,
        cookies: vec![secret_pass("SECRET-NEW")],
    }
}

fn gate(centre: &str) -> PageNote {
    PageNote::Gate(Gate {
        server: "cloudflare".into(),
        mitigated: "challenge".into(),
        reference: Some(("8f1a2b3c4d5e6f70".into(), centre.into())),
    })
}

const CARD: Sight = Sight {
    place: Place::OnCard,
    is_hidden: false,
};

const UNSEEN: Sight = Sight {
    place: Place::OutOfSight,
    is_hidden: false,
};

/// A check whose first page starts out of sight and stays, whose first answer the site refuses, and in
/// whose second page nothing happens.
fn refused_check(story: &mut CheckStory, start: Instant) {
    let at = |tenths: u64| start + Duration::from_millis(tenths * 100);
    story.held_before(&vec![secret_pass("SECRET-OLD")], at(1));
    story.loading(at(2));
    story.note(PageNote::AskedWith(vec![seen("SECRET-OLD")]), at(3));
    story.note(gate("AMS"), at(4));
    story.answered(&answer(403, true), at(4));
    story.started(UNSEEN, (420, 320), at(5));
    story.note(
        PageNote::NotLoaded {
            what: Part::Widget,
            kind: "Script".into(),
            why: "net::ERR_FAILED".into(),
        },
        at(6),
    );
    let hidden = Sight {
        is_hidden: true,
        ..UNSEEN
    };
    story.calls_viewer(Call::PageStays, at(24));
    story.is_at(CARD, at(25));
    story.is_at(hidden, at(26));
    story.is_at(CARD, at(27));
    story.is_at(CARD, at(28));
    story.pressed(at(45));
    story.note(PageNote::PassCame(seen("SECRET-NEW")), at(60));
    story.loading(at(61));
    story.note(
        PageNote::AskedWith(vec![seen("SECRET-OLD"), seen("SECRET-NEW")]),
        at(62),
    );
    story.note(gate("FRA"), at(63));
    let refusal = Refusal {
        count: 1,
        after_press: Duration::from_secs(1),
    };
    story.answered(&answer(403, true), at(63));
    story.asked_again(&refusal, true, at(63));
    story.started(CARD, (420, 320), at(64));
    story.stands_still(at(85));
    story.ended(&Outcome::Waiting(CHECK_REFUSED.to_owned()), at(90));
}

#[test]
fn a_check_can_be_followed_from_its_lines_alone() {
    let start = Instant::now();
    let ((), log) = captured(|| {
        let mut story = CheckStory::begin(true, "r7", start).expect("story");
        refused_check(&mut story, start);
    });
    let lines: Vec<&str> = log.text.lines().collect();
    assert!(
        lines.iter().all(|line| line.contains("id=r7")),
        "{}",
        log.text
    );
    let expected = [
        "began; passes in the browser: pass 1 (from before), whole domain, path /, secure",
        "the page is asked for: the check begins",
        "answered: 403 a challenge page, server cloudflare, cf-mitigated challenge, reference 8f1a2b3c4d5e6f70, data centre AMS; asked for with: pass 1 (from before)",
        "the page starts visible out of the viewer's sight, 420 x 320",
        "a file of Cloudflare's widget did not load (Script): net::ERR_FAILED",
        "from now on for the viewer: its page does not go on by itself",
        "the page is now visible on the card",
        "the page is now hidden out of the viewer's sight",
        "the page is now visible on the card",
        "the viewer pressed in the page, 4.0 s after it started",
        "pass 2 (new) came: whole domain",
        "the page loads itself after a press",
        "data centre FRA (the page before came from AMS: the connection has changed); asked for with: pass 1 (from before), whole domain, path /, secure; pass 2 (new)",
        "the site did not accept the answer, although a new pass had come of it; refusals so far: 1",
        "the page starts visible on the card",
        "nothing happens in the page; the viewer may load it again",
        "ended: refused, ",
    ];
    assert_eq!(lines.len(), expected.len(), "{}", log.text);
    for (line, part) in lines.iter().zip(expected) {
        assert!(line.contains(part), "{part:?} is not in {line:?}");
    }
    let last = lines.last().expect("a line");
    for part in [
        "after=9.0 s",
        "Pages 2, presses 1, refusals 1, loaded again 0, files lost 1",
        "Passes that came: pass 2 (new). Last answer: 403 a challenge page from FRA",
    ] {
        assert!(last.contains(part), "{part:?} is not in {last:?}");
    }
}

#[test]
fn no_line_holds_a_secret_and_none_is_for_the_ordinary_log() {
    let start = Instant::now();
    let ((), log) = captured(|| {
        let mut story = CheckStory::begin(true, "r7", start).expect("story");
        refused_check(&mut story, start);
        story.answered(&answer(302, false), start);
        story.goes_on_for("r8", start);
        story.note(PageNote::ProcessEnded("the page's".into()), start);
        let mut kept = seen("SECRET-X");
        kept.held_back = Some("SameSiteStrict".into());
        story.note(PageNote::PassCame(kept.clone()), start);
        story.note(PageNote::AskedWith(vec![kept]), start);
        story.answered(&answer(200, false), start);
        for outcome in [
            Outcome::Passed {
                user_agent: "SECRET-AGENT".into(),
                cookies: vec![secret_pass("SECRET-NEW")],
                headers: IdentityHeaders::new(),
            },
            Outcome::BrowserClear {
                user_agent: "SECRET-AGENT".into(),
            },
            Outcome::Redirect {
                status: 302,
                location: "https://next.test/SECRET-PATH".into(),
            },
            Outcome::Declined("the viewer closed the window".into()),
        ] {
            story.ended(&outcome, start);
        }
    });
    assert!(log.text.contains("leads to next.test"), "{}", log.text);
    assert!(log.text.contains("id=r8"), "{}", log.text);
    for secret in SECRETS {
        assert!(!log.text.contains(secret), "{secret} in {}", log.text);
    }
    assert!(log.nothing_above(Level::DEBUG));
}

#[test]
fn without_the_detailed_log_there_is_no_story() {
    let ((), log) = captured(|| {
        assert!(CheckStory::begin(false, "r7", Instant::now()).is_none());
    });
    assert_eq!(log.text, "");
}

#[test]
fn a_page_full_of_lost_files_and_a_check_full_of_passes_stay_short() {
    let now = Instant::now();
    let ((), log) = captured(|| {
        let mut story = CheckStory::begin(true, "r7", now).expect("story");
        for _ in 0..100 {
            let note = PageNote::NotLoaded {
                what: Part::ChallengeFile,
                kind: "XHR".into(),
                why: "status 500".into(),
            };
            story.note(note, now);
        }
        assert_eq!(story.totals.lost_files, 100);
        for number in 0..100 {
            story.name(&CookieValue::new(number.to_string()), false);
        }
        assert_eq!(story.passes.len(), MAX_PASSES);
    });
    assert_eq!(log.count(Level::DEBUG), 8);
}

#[test]
fn a_page_that_is_loaded_again_says_why() {
    let now = Instant::now();
    let ((), log) = captured(|| {
        let mut story = CheckStory::begin(true, "r7", now).expect("story");
        story.loading(now);
        for why in [Why::ViewerAsked, Why::WaitedTooLong] {
            story.asks(why);
            story.loading(now);
        }
        story.loading(now);
        story.ended(&Outcome::Waiting("the app closed".into()), now);
    });
    for part in [
        "the viewer wants it loaded again",
        "it had waited too long for its turn",
        "loads itself; nobody had pressed in it",
        "ended: not passed, the app closed",
        "loaded again 2",
    ] {
        assert!(log.text.contains(part), "{part:?} in {}", log.text);
    }
}
