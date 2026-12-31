//! Owns one active hidden `WebViewResolver` session and its throwaway profile folder.

use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use cloudflare_bridge::{
    read_resolve_reply, read_resolve_request, HelperStatus, PassCookie, ResolveOutcome,
    ResolveRequest,
};
use cloudflare_window::home_guard::allows_home;
use cloudflare_window::page_address::is_public_page;
use cloudflare_window::resolve_base64::{decode_utf8, encode};
use cloudflare_window::resolve_blacklist::ResolveMatcher;
use cloudflare_window::resolve_queue::{ResolveSessionState, ResolveStep};
use tao::event_loop::{EventLoopProxy, EventLoopWindowTarget};
use tao::window::Window;
use url::Url;

use crate::browser_view::BrowserContext;
use crate::helper_events::HelperEvent;
use crate::outbox::Outbox;
use crate::resolve_view::{
    open_resolve_view, ResolveBrowserEvent, ResolveBrowserSource, ResolveLaunchSpec,
    ResolveProfiles, ResolveView, RESOLVE_PROFILE_FOLDERS,
};

pub(crate) struct PageResolve {
    pub(crate) id: String,
    pub(crate) profile_dir: PathBuf,
    view: ResolveView,
    _window: Rc<Window>,
    browser_events: ResolveBrowserSource,
    script: Option<String>,
    state: ResolveSessionState,
    finished: bool,
}

pub(crate) struct ResolveOpenParts<'a> {
    pub(crate) target: &'a EventLoopWindowTarget<HelperEvent>,
    pub(crate) context: &'a BrowserContext,
    pub(crate) proxy: EventLoopProxy<HelperEvent>,
    pub(crate) outbox: &'a Outbox,
    pub(crate) profiles: &'a ResolveProfiles,
    /// The pass of the page's site, if the app keeps one.
    pub(crate) clearance: Option<PassCookie>,
}

impl PageResolve {
    /// Opens one hidden resolver window for `id`, or writes a terminal outcome immediately on error.
    pub(crate) fn open(id: &str, parts: ResolveOpenParts<'_>) -> Option<Self> {
        let Some(request) = read_resolve_request(&parts.outbox.exchange, id) else {
            finish_early(parts.outbox, id, false, "resolve request file unavailable");
            return None;
        };
        let built = build_launch_spec(request, parts.profiles, parts.clearance);
        let (spec, script, timeout) = match built {
            Ok(built) => built,
            Err(reason) => {
                finish_early(parts.outbox, id, false, &reason);
                return None;
            }
        };
        let profile_dir = spec.profile_dir.clone();
        if let Err(error) = make_profile_folder(&profile_dir) {
            finish_early(
                parts.outbox,
                id,
                false,
                &format!("cannot create resolve profile: {error}"),
            );
            return None;
        }
        let source = ResolveBrowserSource::new(id.to_owned(), parts.proxy);
        match open_resolve_view(parts.target, parts.context, spec, source.clone()) {
            Ok((view, window)) => {
                parts.outbox.resolve_open(id);
                Some(Self {
                    id: id.to_owned(),
                    profile_dir,
                    view,
                    _window: window,
                    browser_events: source,
                    script,
                    state: ResolveSessionState::new(Instant::now(), timeout),
                    finished: false,
                })
            }
            Err((gone, reason)) => {
                let _ = std::fs::remove_dir_all(&profile_dir);
                finish_early(parts.outbox, id, gone, &reason);
                None
            }
        }
    }

    /// Drains queued platform browser events; returns `true` when this resolve has finished.
    pub(crate) fn drain_browser(&mut self, out: &Outbox) -> bool {
        let now = Instant::now();
        while !self.finished {
            let Some(event) = self.browser_events.take_event() else {
                break;
            };
            self.handle_browser_event(event, now, out);
        }
        self.pump(out, now)
    }

    /// Polls for any pending `resolvereply` file and checks timeouts; returns `true` when finished.
    pub(crate) fn tick(&mut self, out: &Outbox) -> bool {
        if self.finished {
            return true;
        }
        if let Some(seq) = self.state.awaiting_reply() {
            if let Some(reply) = read_resolve_reply(&out.exchange, &self.id, seq) {
                self.state.on_reply(seq, reply);
            }
        }
        self.pump(out, Instant::now())
    }

    /// Another page waits for this window: true when this one had its turn and has ended.
    pub(crate) fn give_way(&mut self, out: &Outbox) -> bool {
        let now = Instant::now();
        self.state.give_way(now) && self.pump(out, now)
    }

    /// Marks this resolve cancelled (caller drops it immediately after to destroy the window).
    pub(crate) fn cancel(&mut self, out: &Outbox) {
        if self.finished {
            return;
        }
        self.finished = true;
        out.status(&HelperStatus::ResolveDone {
            id: self.id.clone(),
            gone: false,
            reason: Some("cancelled".to_owned()),
        });
    }

    fn handle_browser_event(&mut self, event: ResolveBrowserEvent, now: Instant, out: &Outbox) {
        match event {
            ResolveBrowserEvent::UserAgent(ua) => self.state.set_user_agent(ua),
            ResolveBrowserEvent::Answered(is_challenge) => self.state.answered(is_challenge, now),
            ResolveBrowserEvent::Intercept(matched) => self.state.push_intercept(matched, now),
            ResolveBrowserEvent::Additional(matched) => self.state.push_additional(matched),
            ResolveBrowserEvent::RunScript => self.run_script(),
            ResolveBrowserEvent::ScriptValue(raw) => {
                self.state.push_script_base64(encode(raw.as_bytes()));
            }
            ResolveBrowserEvent::Unavailable { gone, reason } => {
                self.finish_unavailable(out, gone, reason);
            }
        }
    }

    fn run_script(&self) {
        let Some(script) = self.script.as_deref() else {
            return;
        };
        let source = self.browser_events.clone();
        self.view.evaluate(script, move |raw| {
            source.send(ResolveBrowserEvent::ScriptValue(raw));
        });
    }

    fn pump(&mut self, out: &Outbox, now: Instant) -> bool {
        while !self.finished {
            match self.state.advance(now) {
                ResolveStep::Wait => break,
                ResolveStep::EmitEvent { seq, event } => {
                    out.resolve_event(&self.id, seq, &event);
                }
                ResolveStep::Finish(outcome) => {
                    self.finished = true;
                    out.resolve_result(&self.id, &outcome);
                    let reason = match outcome {
                        ResolveOutcome::Failed { reason, .. } => Some(reason),
                        _ => None,
                    };
                    out.status(&HelperStatus::ResolveDone {
                        id: self.id.clone(),
                        gone: false,
                        reason,
                    });
                }
            }
        }
        self.finished
    }

    fn finish_unavailable(&mut self, out: &Outbox, gone: bool, reason: String) {
        if self.finished {
            return;
        }
        self.finished = true;
        let outcome = if gone {
            ResolveOutcome::Gone {
                reason: reason.clone(),
            }
        } else {
            ResolveOutcome::Failed {
                reason: reason.clone(),
                user_agent: None,
            }
        };
        out.resolve_result(&self.id, &outcome);
        out.status(&HelperStatus::ResolveDone {
            id: self.id.clone(),
            gone,
            reason: Some(reason),
        });
    }
}

fn build_launch_spec(
    mut request: ResolveRequest,
    profiles: &ResolveProfiles,
    clearance: Option<PassCookie>,
) -> Result<(ResolveLaunchSpec, Option<String>, Duration), String> {
    let url = Url::parse(&request.url).map_err(|_| "invalid resolve URL".to_owned())?;
    if !is_public_page(&url) && !allows_home() {
        return Err("the page is not on the internet".to_owned());
    }
    let guard = profiles
        .guard()
        .map_err(|error| format!("nothing keeps the page out of the viewer's network: {error}"))?;
    let matcher = Arc::new(ResolveMatcher::compile(
        &request.intercept_url,
        &request.additional_urls,
    )?);
    let script = match request.script_base64.as_deref() {
        Some(encoded) => {
            Some(decode_utf8(encoded).ok_or_else(|| "invalid base64 resolve script".to_owned())?)
        }
        None => None,
    };
    if clearance.is_some() {
        // A pass is good only in the browser it was given to, which is this one as it is.
        request.user_agent = None;
        request
            .headers
            .retain(|(name, _)| !name.eq_ignore_ascii_case("user-agent"));
    }
    let timeout = Duration::from_millis(request.timeout_ms);
    let profile_dir = profiles.root.join(&request.id);
    let spec = ResolveLaunchSpec {
        id: request.id,
        url,
        referer: request.referer,
        headers: request.headers,
        user_agent: request.user_agent,
        clearance,
        script: script.clone(),
        matcher,
        profile_dir,
        browser: profiles.browser(),
        guard,
    };
    Ok((spec, script, timeout))
}

/// The resolve's throwaway folder, where the platform uses one (see `RESOLVE_PROFILE_FOLDERS`).
fn make_profile_folder(path: &std::path::Path) -> std::io::Result<()> {
    if RESOLVE_PROFILE_FOLDERS {
        std::fs::create_dir_all(path)
    } else {
        Ok(())
    }
}

fn finish_early(out: &Outbox, id: &str, gone: bool, reason: &str) {
    let outcome = if gone {
        ResolveOutcome::Gone {
            reason: reason.to_owned(),
        }
    } else {
        ResolveOutcome::Failed {
            reason: reason.to_owned(),
            user_agent: None,
        }
    };
    out.resolve_result(id, &outcome);
    out.status(&HelperStatus::ResolveDone {
        id: id.to_owned(),
        gone,
        reason: Some(reason.to_owned()),
    });
}
