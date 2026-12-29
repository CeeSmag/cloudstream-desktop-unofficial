//! The course of one check for the detailed log: what each page did, what the viewer did, which
//! passes came and went, and one line at the end that sums it up.
//!
//! A check only has a story when it began with the detailed log on, so nothing here costs anything
//! else. Every line carries the check's id. Passes are named by the order they were met in; their
//! values are compared and never written.

use std::fmt;
use std::time::{Duration, Instant, SystemTime};

use cloudflare_bridge::{
    CookieExpiry, CookieValue, Outcome, PassCookie, CHECK_REFUSED, CHECK_STOOD_STILL,
    CLEARANCE_COOKIE,
};

use crate::page_notes::{secs_until, Gate, PageNote, PassSeen, Reach};
use crate::verification::{Cookies, MainResponse, ObservedResponse};
use crate::viewer_need::{Refusal, ViewerSign};

/// Most files that did not load named for one page.
const MAX_LOST_FILES: u32 = 8;
/// Most passes told apart in one check.
const MAX_PASSES: usize = 20;

/// Why the app asked for a page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Why {
    First,
    /// It had started where the viewer did not see it.
    WhereSeen,
    /// Nothing had come of it before the viewer's eyes.
    StoodStill,
}

impl fmt::Display for Why {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::First => "the check begins",
            Self::WhereSeen => "it starts again where the viewer sees it",
            Self::StoodStill => "nothing had come of the last one, so it is loaded again",
        })
    }
}

/// Where a check's page is, as far as the viewer is concerned.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Place {
    OnCard,
    OutOfSight,
    OwnWindow,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Sight {
    pub(crate) place: Place,
    /// The browser is told that nobody sees the page.
    pub(crate) is_hidden: bool,
}

impl fmt::Display for Sight {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let place = match self.place {
            Place::OnCard => "on the card",
            Place::OutOfSight => "out of the viewer's sight",
            Place::OwnWindow => "in a window of its own",
        };
        let state = if self.is_hidden { "hidden" } else { "visible" };
        write!(formatter, "{state} {place}")
    }
}

struct KnownPass {
    value: CookieValue,
    is_old: bool,
}

/// The page being told of.
#[derive(Default)]
struct Page {
    number: u32,
    started: Option<Instant>,
    box_since: Option<Instant>,
    was_answered: bool,
    asked_with: Option<String>,
    gate: Option<Gate>,
    lost_files: u32,
}

#[derive(Default)]
struct Totals {
    boxes: u32,
    ticks: u32,
    presses: u32,
    refusals: u8,
    reloads: u32,
    lost_files: u32,
    ended_processes: u32,
    passes: Vec<String>,
    last_answer: Option<String>,
}

pub(crate) struct CheckStory {
    id: String,
    began: Instant,
    page: Page,
    why: Option<Why>,
    sight: Option<Sight>,
    /// The data centre that answered last.
    centre: Option<String>,
    passes: Vec<KnownPass>,
    totals: Totals,
}

fn seconds(time: Duration) -> String {
    format!("{:.1} s", time.as_secs_f64())
}

fn or_none(list: &[String]) -> String {
    if list.is_empty() {
        "none".to_owned()
    } else {
        list.join("; ")
    }
}

fn cookie_reach(cookie: &PassCookie) -> Reach {
    let end = match cookie.expires() {
        CookieExpiry::Session => None,
        CookieExpiry::At(end) => end.duration_since(SystemTime::UNIX_EPOCH).ok(),
    };
    Reach {
        whole_domain: cookie.domain().to_browser().starts_with('.'),
        path: cookie.path().to_owned(),
        secure: cookie.is_secure(),
        partitioned: None,
        secs_left: end.and_then(|end| secs_until(end.as_secs_f64(), SystemTime::now())),
    }
}

impl CheckStory {
    /// The story of a check that begins now; None unless `is_told`.
    pub(crate) fn begin(is_told: bool, id: &str, now: Instant) -> Option<Self> {
        is_told.then(|| Self {
            id: id.to_owned(),
            began: now,
            page: Page::default(),
            why: Some(Why::First),
            sight: None,
            centre: None,
            passes: Vec::new(),
            totals: Totals::default(),
        })
    }

    fn tell(&self, now: Instant, text: fmt::Arguments<'_>) {
        let after = seconds(now.saturating_duration_since(self.began));
        tracing::debug!(id = %self.id, page = self.page.number, %after, "check: {text}");
    }

    /// The name of a pass within this check.
    fn name(&mut self, value: &CookieValue, is_old: bool) -> String {
        let known = self.passes.iter().position(|pass| pass.value == *value);
        let index = known.unwrap_or(self.passes.len());
        if known.is_none() && index < MAX_PASSES {
            let value = value.clone();
            self.passes.push(KnownPass { value, is_old });
        }
        match self.passes.get(index) {
            Some(pass) if pass.is_old => format!("pass {} (from before)", index + 1),
            Some(_) => format!("pass {} (new)", index + 1),
            None => "one more pass".to_owned(),
        }
    }

    /// The passes the browser held before the check.
    pub(crate) fn held_before(&mut self, cookies: &Cookies, now: Instant) {
        let passes: Vec<String> = cookies
            .iter()
            .filter(|cookie| cookie.name() == CLEARANCE_COOKIE)
            .map(|cookie| {
                let name = self.name(cookie.value(), true);
                format!("{name}, {}", cookie_reach(cookie))
            })
            .collect();
        let passes = or_none(&passes);
        self.tell(now, format_args!("began; passes in the browser: {passes}"));
    }

    /// The app asks for a page, for the reason `why`.
    pub(crate) fn asks(&mut self, why: Why) {
        self.why = Some(why);
        self.totals.reloads += u32::from(why == Why::StoodStill);
    }

    /// A page is on its way, asked for by the app or by the page before it.
    pub(crate) fn loading(&mut self, now: Instant) {
        let was_answered = self.page.was_answered;
        self.page = Page {
            number: self.page.number + 1,
            ..Page::default()
        };
        match self.why.take() {
            Some(Why::StoodStill) => {
                let (why, tries) = (Why::StoodStill, self.totals.reloads);
                self.tell(
                    now,
                    format_args!("the page is asked for: {why}, time {tries}"),
                );
            }
            Some(why) => self.tell(now, format_args!("the page is asked for: {why}")),
            None if was_answered => {
                self.tell(
                    now,
                    format_args!("the page loads itself after the viewer's answer"),
                );
            }
            None => self.tell(
                now,
                format_args!("the page loads itself; nobody had answered it"),
            ),
        }
    }

    pub(crate) fn note(&mut self, note: PageNote, now: Instant) {
        match note {
            PageNote::Widget(report) => match report.code {
                Some(code) => {
                    self.tell(
                        now,
                        format_args!("the widget reports: {} {code}", report.event),
                    );
                }
                None => self.tell(now, format_args!("the widget reports: {}", report.event)),
            },
            PageNote::NotLoaded { what, kind, why } => {
                self.lost_file(now, format_args!("{what} did not load ({kind}): {why}"));
            }
            PageNote::AskedWith(passes) => self.asked_with(&passes),
            PageNote::PassCame(pass) => self.pass_came(&pass, now),
            PageNote::Gate(gate) => self.page.gate = Some(gate),
            PageNote::ProcessEnded(what) => {
                self.totals.ended_processes += 1;
                self.tell(now, format_args!("a process of the browser ended: {what}"));
            }
        }
    }

    fn lost_file(&mut self, now: Instant, text: fmt::Arguments<'_>) {
        self.page.lost_files += 1;
        self.totals.lost_files += 1;
        if self.page.lost_files <= MAX_LOST_FILES {
            self.tell(now, text);
        }
    }

    fn asked_with(&mut self, passes: &[PassSeen]) {
        let passes: Vec<String> = passes
            .iter()
            .map(|pass| {
                let name = self.name(&pass.value, false);
                match &pass.held_back {
                    Some(why) => format!("not {name}, held back by the browser: {why}"),
                    None => format!("{name}, {}", pass.reach),
                }
            })
            .collect();
        self.page.asked_with = Some(or_none(&passes));
    }

    fn pass_came(&mut self, pass: &PassSeen, now: Instant) {
        let name = self.name(&pass.value, false);
        self.totals.passes.push(name.clone());
        self.totals.passes.truncate(MAX_PASSES);
        match &pass.held_back {
            Some(why) => self.tell(
                now,
                format_args!("{name} came, but the browser did not keep it: {why}"),
            ),
            None => self.tell(now, format_args!("{name} came: {}", pass.reach)),
        }
    }

    /// The main answer for the page.
    pub(crate) fn answered(&mut self, observed: &ObservedResponse, now: Instant) {
        let response = &observed.response;
        let gate = self.page.gate.take();
        let from = gate.as_ref().map(|gate| self.gate_text(gate));
        let from = from.unwrap_or_default();
        let centre = gate.and_then(|gate| gate.reference);
        let centre = centre.map(|(_, centre)| format!(" from {centre}"));
        let sent = self.page.asked_with.take();
        let sent = sent.as_deref().unwrap_or("not known");
        let what = answer_text(response);
        self.tell(
            now,
            format_args!("answered: {what}{from}; asked for with: {sent}"),
        );
        self.totals.last_answer = Some(format!("{what}{}", centre.unwrap_or_default()));
    }

    fn gate_text(&mut self, gate: &Gate) -> String {
        let (server, mitigated) = (&gate.server, &gate.mitigated);
        let text = format!(", server {server}, cf-mitigated {mitigated}");
        let Some((number, centre)) = &gate.reference else {
            return text;
        };
        let before = self.centre.replace(centre.clone());
        let moved = before.filter(|before| before != centre).map(|before| {
            format!(" (the page before came from {before}: the connection has changed)")
        });
        let moved = moved.unwrap_or_default();
        format!("{text}, reference {number}, data centre {centre}{moved}")
    }

    /// The page is there and its scripts start.
    pub(crate) fn started(&mut self, sight: Sight, size: (u32, u32), now: Instant) {
        self.page.started = Some(now);
        self.sight = Some(sight);
        let (width, height) = size;
        self.tell(
            now,
            format_args!("the page starts {sight}, {width} x {height}"),
        );
    }

    /// Notes where the page is now; says so when that has changed.
    pub(crate) fn is_at(&mut self, sight: Sight, now: Instant) {
        if self.page.started.is_some() && self.sight.replace(sight) != Some(sight) {
            self.tell(now, format_args!("the page is now {sight}"));
        }
    }

    pub(crate) fn box_appeared(&mut self, now: Instant) {
        self.totals.boxes += 1;
        self.page.box_since = Some(now);
        let after = self.since(self.page.started, now);
        self.tell(
            now,
            format_args!("its box waits for a tick, {after} after the page started"),
        );
    }

    fn since(&self, start: Option<Instant>, now: Instant) -> String {
        let start = start.unwrap_or(self.began);
        seconds(now.saturating_duration_since(start))
    }

    pub(crate) fn viewer_seen(&mut self, sign: ViewerSign, now: Instant) {
        let after = self.since(self.page.box_since.or(self.page.started), now);
        match sign {
            ViewerSign::Tick => {
                self.page.was_answered = true;
                self.totals.ticks += 1;
                self.tell(now, format_args!("the viewer ticked the box after {after}"));
            }
            ViewerSign::Press => {
                self.totals.presses += 1;
                self.tell(
                    now,
                    format_args!("the viewer pressed in the page after {after}"),
                );
            }
        }
    }

    /// The site sent one more challenge after a page the viewer had seen.
    pub(crate) fn asked_again(&mut self, refusal: &Refusal, new_pass: Option<bool>, now: Instant) {
        self.totals.refusals = refusal.count;
        let pass = match new_pass {
            Some(true) => "although the browser holds a new pass",
            Some(false) => "and the helper finds no new pass in the browser",
            None => "and nobody looked for a new pass",
        };
        let what = if refusal.is_of_an_answer() {
            "the site did not accept the answer"
        } else {
            "the site asks again, nobody had answered"
        };
        self.tell(
            now,
            format_args!("{what}, {pass}; refusals so far: {}", refusal.count),
        );
    }

    /// Another request speaks for the check from now on.
    pub(crate) fn goes_on_for(&mut self, id: &str, now: Instant) {
        self.tell(now, format_args!("goes on for request {id}"));
        id.clone_into(&mut self.id);
    }

    /// The check has its end: one line that sums it up.
    pub(crate) fn ended(&mut self, outcome: &Outcome, now: Instant) {
        let (how, why) = ending(outcome);
        let Totals {
            boxes,
            ticks,
            presses,
            refusals,
            reloads,
            lost_files,
            ended_processes,
            ..
        } = self.totals;
        let pages = self.page.number;
        let passes = or_none(&self.totals.passes);
        let last = self.totals.last_answer.as_deref().unwrap_or("none");
        self.tell(now, format_args!(
            "ended: {how}, {why}. Pages {pages}, boxes {boxes}, ticks {ticks}, presses {presses}, \
             refusals {refusals}, loaded again {reloads}, files lost {lost_files}, \
             browser processes ended {ended_processes}. Passes that came: {passes}. Last answer: {last}"
        ));
    }
}

fn answer_text(response: &MainResponse) -> String {
    let what = if response.is_interstitial() {
        "a challenge page"
    } else if response.challenge {
        "a challenge that is no page"
    } else if response.site_answered() {
        "the site itself"
    } else {
        "a page of Cloudflare's gate or of the site"
    };
    let to = response
        .redirect
        .as_ref()
        .and_then(url::Url::host_str)
        .map(|host| format!(", leads to {host}"));
    format!("{} {what}{}", response.status, to.unwrap_or_default())
}

/// How a check ended, in one word and in plain ones.
fn ending(outcome: &Outcome) -> (&'static str, &str) {
    match outcome {
        Outcome::Passed { .. } => ("passed", "its pass goes to the plugin"),
        Outcome::BrowserClear { .. } => (
            "passed",
            "the site does not check this browser, so there is no pass and the browser makes the requests",
        ),
        Outcome::Redirect { .. } => ("passed", "the address leads to another site"),
        Outcome::Declined(reason) | Outcome::Waiting(reason) => match reason.as_str() {
            CHECK_REFUSED => ("refused", reason),
            CHECK_STOOD_STILL => ("no box", reason),
            _ => ("not passed", reason),
        },
    }
}

#[cfg(test)]
#[path = "check_story_tests.rs"]
mod tests;
