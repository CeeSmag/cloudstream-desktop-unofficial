//! Owns each verification request and the lifetime of its native browser.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::time::{Duration, Instant};

use cloudflare_bridge::{
    ExchangeFolders, FetchOutcome, FetchRequest, HelperCommand, HelperStatus, Outcome, PageInput,
    VerifyRequest,
};
use cloudflare_window::resolve_queue::WaitingPage;
use tao::event::{Event, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy, EventLoopWindowTarget};
use tao::window::WindowId;

use crate::browser_view::BrowserContext;
use crate::card_desk::{CardDesk, Wish};
use crate::check_course::{next_unseen, Call};
use crate::check_window::{id_of, take_input};
use crate::context_reaper::{contexts_to_release, ContextLimits, ContextState};
use crate::context_slimming::SlimDelays;
use crate::helper_events::HelperEvent;
use crate::input_threads::start_input_threads;
use crate::log_switch::{tell_setup, LogSwitch};
use crate::outbox::Outbox;
use crate::resolve_manager::{ResolveHost, ResolveManager};
use crate::resolve_view::ResolveProfiles;
use crate::site_window::{SiteWindow, WindowParts};

const TICK: Duration = Duration::from_millis(400);
/// Faster poll cadence while a browser fetch is in flight, so pages on `browserOnly` origins do
/// not pay up to 400 ms of idle timer sleep on every request.
const ACTIVE_FETCH_TICK: Duration = Duration::from_millis(25);
/// Verified windows the helper keeps when the app does not say (the app always does).
pub(crate) const DEFAULT_MAX_WINDOWS: usize = 4;
/// A verified window nobody has used for this long is released, whatever the limit: a site whose
/// requests go through the browser fetches often, the others need their window only as a fallback.
const CONTEXT_IDLE_TTL: Duration = Duration::from_secs(120);
/// Shorter TTL for cookie-passed windows that never needed a browser fetch: OkHttp confirms
/// cookies within ~1-2 s, so unused fallback windows can be released quickly (like upstream
/// `CloudflareKiller`) while `BrowserClear` / `browserOnly` origins still keep [`CONTEXT_IDLE_TTL`].
const COOKIE_PASS_IDLE_TTL: Duration = Duration::from_secs(20);
/// A window used within this time is kept even above the limit, so a burst of sites that each
/// verify at once does not release a window the sidecar is about to use.
const CONTEXT_GRACE: Duration = Duration::from_secs(30);
/// How long a passed window keeps the site's own page (`context_slimming.rs`): a fetch that is about
/// to come meets the real page, and a later one the small page.
const SLIM_AFTER: SlimDelays = SlimDelays {
    needs_browser: Duration::from_secs(10),
    has_cookies: Duration::from_secs(3),
};

pub(crate) struct HelperConfig {
    pub(crate) exchange: ExchangeFolders,
    pub(crate) profile: PathBuf,
    /// Root directory where per-resolve throwaway browser profiles are created and deleted.
    pub(crate) resolve_profiles: PathBuf,
    /// Verified browser windows kept (each is a browser process).
    pub(crate) max_windows: usize,
}

struct HelperState {
    sites: HashMap<String, SiteWindow>,
    windows: HashMap<WindowId, String>,
    known: HashSet<String>,
    card: CardDesk,
    context: BrowserContext,
    resolves: ResolveManager,
    outbox: Outbox,
    proxy: EventLoopProxy<HelperEvent>,
    next_tick: Instant,
    limits: ContextLimits,
    max_windows: usize,
    log: LogSwitch,
    #[cfg(target_os = "linux")]
    tick_wakeup: crate::webkit_environment::LinuxTickWakeup,
}

pub(crate) fn run(config: HelperConfig, log: LogSwitch) -> ! {
    tell_setup(config.max_windows);
    let event_loop = EventLoopBuilder::<HelperEvent>::with_user_event().build();
    let proxy = event_loop.create_proxy();
    start_input_threads(&proxy, config.exchange.clone());
    let mut state = HelperState {
        sites: HashMap::new(),
        windows: HashMap::new(),
        known: HashSet::new(),
        card: CardDesk::default(),
        context: BrowserContext::new(&config.profile),
        resolves: ResolveManager::new(
            ResolveProfiles::new(config.resolve_profiles),
            config.max_windows,
        ),
        outbox: Outbox {
            exchange: config.exchange,
        },
        proxy,
        next_tick: Instant::now() + TICK,
        limits: ContextLimits::new(config.max_windows, CONTEXT_IDLE_TTL, CONTEXT_GRACE)
            .with_cookie_pass_ttl(COOKIE_PASS_IDLE_TTL),
        max_windows: config.max_windows,
        log,
        #[cfg(target_os = "linux")]
        tick_wakeup: crate::webkit_environment::LinuxTickWakeup::default(),
    };
    event_loop.run(move |event, target, flow| {
        state.handle(event, target, flow);
        if *flow != ControlFlow::Exit {
            state.tick_if_due(target);
            #[cfg(target_os = "linux")]
            state.tick_wakeup.schedule(state.next_tick);
            *flow = ControlFlow::WaitUntil(state.next_tick);
        }
    })
}

impl HelperState {
    fn handle(
        &mut self,
        event: Event<'_, HelperEvent>,
        target: &EventLoopWindowTarget<HelperEvent>,
        flow: &mut ControlFlow,
    ) {
        match event {
            Event::WindowEvent {
                window_id, event, ..
            } => self.window_event(window_id, event),
            Event::UserEvent(
                HelperEvent::Command(HelperCommand::Quit) | HelperEvent::InputClosed,
            ) => {
                for site in self.sites.values_mut() {
                    site.close("the app closed", &self.outbox);
                    site.fetches.abandon(&self.outbox);
                }
                self.resolves.shutdown(&self.outbox);
                *flow = ControlFlow::Exit;
            }
            Event::UserEvent(event) => self.user_event(event, target),
            _ => {}
        }
    }

    fn user_event(&mut self, event: HelperEvent, target: &EventLoopWindowTarget<HelperEvent>) {
        match event {
            HelperEvent::Command(command) => self.command(command, target),
            HelperEvent::Fetch(request) => self.fetch(&request),
            HelperEvent::Browser { id } => {
                let mut deferred = Vec::new();
                if let Some(site) = self.sites.get_mut(&id) {
                    site.drain_browser(&self.outbox);
                    deferred = site.take_deferred();
                }
                self.retain_context(&id);
                for request in deferred {
                    self.open_or_join(request, target, false);
                }
                self.serve_card();
            }
            HelperEvent::ResolveBrowser { id } => {
                let host = ResolveHost {
                    site_windows: self.resolve_busy_sites(),
                    target,
                    context: &self.context,
                    proxy: &self.proxy,
                    out: &self.outbox,
                };
                self.resolves.on_browser_event(&id, host);
                self.schedule_fast_tick_if_needed();
            }
            HelperEvent::Polled { window, id, raw } => {
                if let Some(site) = self.sites.get_mut(&window) {
                    site.fetches.complete(&id, &raw, &self.outbox);
                    site.touch();
                }
            }
            HelperEvent::InputClosed => {}
        }
    }

    fn command(&mut self, command: HelperCommand, target: &EventLoopWindowTarget<HelperEvent>) {
        match command {
            HelperCommand::Verify(request) => self.verify(request, target, false),
            HelperCommand::Present(request) => self.verify(request, target, true),
            // Only Windows sends a separate command once the helper may come to the front.
            HelperCommand::Show { id, .. } => {
                let activate = cfg!(not(windows));
                self.show(
                    &id,
                    Wish {
                        look: true,
                        activate,
                    },
                );
            }
            HelperCommand::Activate { id, .. } => {
                let wish = Wish {
                    look: false,
                    activate: true,
                };
                self.show(&id, wish);
            }
            HelperCommand::Cancel { id } => {
                if let Some(key) = self.key_holding(&id) {
                    if let Some(site) = self.sites.get_mut(&key) {
                        site.retire(&id, "verification was cancelled", &self.outbox);
                    }
                    self.retain_context(&key);
                    self.serve_card();
                }
            }
            HelperCommand::LoadAgain { id } => self.load_again(&id),
            HelperCommand::Card(card) => {
                self.card.place(card);
                self.serve_card();
            }
            HelperCommand::Input(input) => self.page_input(&input),
            HelperCommand::Resolve { id, clearance } => {
                let host = ResolveHost {
                    site_windows: self.resolve_busy_sites(),
                    target,
                    context: &self.context,
                    proxy: &self.proxy,
                    out: &self.outbox,
                };
                self.resolves.enqueue(WaitingPage { id, clearance }, host);
                self.schedule_fast_tick_if_needed();
            }
            HelperCommand::CancelResolve { id } => {
                let host = ResolveHost {
                    site_windows: self.resolve_busy_sites(),
                    target,
                    context: &self.context,
                    proxy: &self.proxy,
                    out: &self.outbox,
                };
                self.resolves.cancel(&id, host);
                self.schedule_fast_tick_if_needed();
            }
            HelperCommand::DetailedLog(is_on) => {
                self.log.set(is_on);
                tell_setup(self.max_windows);
            }
            HelperCommand::Quit => {}
        }
    }

    /// The viewer did something in the page the app draws, which may have gone meanwhile.
    fn page_input(&self, input: &PageInput) {
        let mut windows = self.sites.values().map(|site| &site.stage.window);
        if !windows.any(|window| take_input(window, input)) {
            tracing::debug!("the page is gone in which the viewer did something");
        }
    }

    fn resolve_busy_sites(&self) -> usize {
        self.sites.values().filter(|site| site.busy()).count()
    }

    /// Puts the right check on the card, and lets the next ones run without the viewer. Then every page
    /// starts that may.
    fn serve_card(&mut self) {
        self.card.serve(&mut self.sites, &self.outbox);
        self.start_unseen_checks();
        for site in self.sites.values_mut() {
            site.let_in();
        }
    }

    /// Goes on whether or not the app has room for its card.
    fn start_unseen_checks(&mut self) {
        let pending = || self.sites.iter().filter(|(_, site)| site.is_pending());
        let running = pending().filter(|(_, site)| site.course().runs_unseen());
        let waiting = pending().filter(|(_, site)| site.waits_unseen());
        let waiting = waiting.map(|(key, site)| (site.opened_at(), key.clone()));
        for key in next_unseen(waiting.collect(), running.count()) {
            if let Some(site) = self.sites.get_mut(&key) {
                site.start_unseen(&self.outbox);
            }
        }
    }

    fn show(&mut self, id: &str, wish: Wish) {
        if let Some(key) = self.key_holding(id) {
            if let Some(site) = self.sites.get_mut(&key).filter(|_| wish.look) {
                site.call_viewer(Call::ViewerAsked);
            }
            if self.card.placement().is_some() {
                self.card.prefer(&key, wish);
            } else if let Some(site) = self.sites.get_mut(&key) {
                site.show(wish.activate);
            }
            self.serve_card();
        }
    }

    fn load_again(&mut self, id: &str) {
        let key = self.key_holding(id);
        if let Some(site) = key.and_then(|key| self.sites.get_mut(&key)) {
            site.load_again();
        }
    }

    /// The window that answers request `id`, whether it owns the check or waits with it.
    fn key_holding(&self, id: &str) -> Option<String> {
        self.sites
            .iter()
            .find(|(_, site)| site.holds(id))
            .map(|(key, _)| key.clone())
    }

    fn verify(
        &mut self,
        request: VerifyRequest,
        target: &EventLoopWindowTarget<HelperEvent>,
        present: bool,
    ) {
        if !self.known.insert(request.id.clone()) {
            if present {
                self.show(&request.id, Wish::default());
            }
            return;
        }
        if !request.can_navigate() {
            self.refuse(
                &request,
                "this verification request cannot be opened as a browser GET".to_owned(),
            );
            return;
        }
        self.open_or_join(request, target, present);
    }

    fn open_or_join(
        &mut self,
        request: VerifyRequest,
        target: &EventLoopWindowTarget<HelperEvent>,
        present: bool,
    ) {
        if let Some(site) = self.sites.values_mut().find(|site| site.joins(&request)) {
            site.join(request.clone());
            if present {
                self.show(&request.id, Wish::default());
            }
            return;
        }
        let parts = WindowParts {
            target,
            context: &mut self.context,
            proxy: self.proxy.clone(),
            card: self.card.placement(),
        };
        let own_window = present && self.card.placement().is_none();
        match SiteWindow::open(parts, request.clone(), own_window) {
            Ok(site) => {
                site.status_open(&self.outbox);
                if let Some(window) = id_of(&site.stage.window) {
                    self.windows.insert(window, request.id.clone());
                }
                if present {
                    self.card.prefer(&request.id, Wish::default());
                }
                self.sites.insert(request.id.clone(), site);
                tracing::debug!(id = %request.id, host = %request.host, windows = self.sites.len(), "verification window opened");
            }
            Err(reason) => self.refuse(&request, reason),
        }
    }

    fn fetch(&mut self, request: &FetchRequest) {
        // The app never sees this request (the helper answers it), so say so: a helper that is
        // serving browser fetches must not be closed as idle.
        self.outbox.status(&HelperStatus::Fetched {
            host: request.host.clone(),
            id: request.id.clone(),
        });
        if let Some(site) = self.sites.values_mut().find(|site| site.can_fetch(request)) {
            site.start_fetch(request, &self.outbox);
            let soon = Instant::now() + ACTIVE_FETCH_TICK;
            if self.next_tick > soon {
                self.next_tick = soon;
            }
        } else {
            self.outbox.fetch_result(
                &request.id,
                &FetchOutcome::gone("no verified browser document is available for this origin"),
            );
        }
    }

    fn tick_if_due(&mut self, target: &EventLoopWindowTarget<HelperEvent>) {
        let now = Instant::now();
        if now < self.next_tick {
            return;
        }
        let ids: Vec<_> = self.sites.keys().cloned().collect();
        for id in ids {
            if let Some(site) = self.sites.get_mut(&id) {
                site.tick(&self.outbox);
            }
            self.retain_context(&id);
        }
        self.release_unused_windows();
        self.serve_card();
        let host = ResolveHost {
            site_windows: self.resolve_busy_sites(),
            target,
            context: &self.context,
            proxy: &self.proxy,
            out: &self.outbox,
        };
        self.resolves.tick(host);
        let fetching =
            self.sites.values().any(SiteWindow::fetching) || self.resolves.needs_fast_tick();
        let follow = self.card.follow_delay(&self.sites);
        self.next_tick = Instant::now() + tick_delay(fetching, follow);
    }

    fn schedule_fast_tick_if_needed(&mut self) {
        if self.resolves.needs_fast_tick() {
            let soon = Instant::now() + ACTIVE_FETCH_TICK;
            if self.next_tick > soon {
                self.next_tick = soon;
            }
        }
    }

    /// Releases the verified windows nobody needs (`context_reaper.rs`); a site that needs its
    /// window again is verified again by the sidecar's existing recovery.
    fn release_unused_windows(&mut self) {
        let states: Vec<ContextState<'_>> = self
            .sites
            .iter()
            .map(|(key, site)| ContextState {
                key,
                passed: site.passed(),
                fetching: site.fetching(),
                needs_browser: site.needs_browser(),
                idle: site.idle(),
            })
            .collect();
        for key in contexts_to_release(&states, &self.limits) {
            tracing::info!(window = %key, "releasing a verified browser window nobody needs");
            self.remove(&key);
        }
        for site in self.sites.values_mut() {
            site.slim_if_quiet(&SLIM_AFTER, &mut self.context);
        }
    }

    fn refuse(&self, request: &VerifyRequest, reason: String) {
        tracing::warn!(host = %request.host, id = %request.id, %reason, "cannot verify the site");
        let result = self
            .outbox
            .answer(request, &Outcome::Declined(reason.clone()));
        self.outbox.status(&HelperStatus::Failed {
            host: request.host.clone(),
            id: request.id.clone(),
            reason: result.err().unwrap_or(reason),
        });
    }

    fn window_event(&mut self, window_id: WindowId, event: WindowEvent<'_>) {
        let Some(id) = self.windows.get(&window_id).cloned() else {
            return;
        };
        if let Some(site) = self.sites.get_mut(&id) {
            match event {
                WindowEvent::CloseRequested => {
                    site.close("the viewer closed the verification window", &self.outbox)
                }
                WindowEvent::Resized(size) => site.resize(size.width, size.height),
                WindowEvent::Moved(_) => site.moved(),
                _ => {}
            }
        }
        self.retain_context(&id);
    }

    fn retain_context(&mut self, id: &str) {
        if self.sites.get(id).is_some_and(SiteWindow::finished) {
            self.remove(id);
        }
        let Some(origin) = self.sites.get(id).and_then(SiteWindow::fetch_origin) else {
            return;
        };
        let replaced: Vec<_> = self
            .sites
            .iter()
            .filter(|(other, site)| other.as_str() != id && site.fetch_origin() == Some(origin))
            .map(|(other, _)| other.clone())
            .collect();
        for other in replaced {
            self.remove(&other);
        }
    }

    fn remove(&mut self, id: &str) {
        if let Some(mut site) = self.sites.remove(id) {
            site.fetches.abandon(&self.outbox);
            if let Some(window) = id_of(&site.stage.window) {
                self.windows.remove(&window);
            }
            tracing::debug!(%id, windows = self.sites.len(), "verification window closed");
        }
    }
}

/// The shorter of what fetches and the card's place call for.
fn tick_delay(any_fetching: bool, follow: Option<Duration>) -> Duration {
    let fetching = any_fetching.then_some(ACTIVE_FETCH_TICK);
    fetching.into_iter().chain(follow).min().unwrap_or(TICK)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tick_delay_is_the_shortest_that_something_calls_for() {
        assert_eq!(tick_delay(true, None), ACTIVE_FETCH_TICK);
        assert_eq!(tick_delay(false, None), TICK);
        assert!(ACTIVE_FETCH_TICK < TICK);
        let (soon, later) = (Duration::from_millis(6), Duration::from_millis(60));
        assert_eq!(tick_delay(false, Some(soon)), soon);
        assert_eq!(tick_delay(true, Some(soon)), soon);
        assert_eq!(tick_delay(true, Some(later)), ACTIVE_FETCH_TICK);
    }
}
