//! Sidecar requests executed in a verified same-origin document.

use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use cloudflare_bridge::{FetchOutcome, FetchRequest};
use cloudflare_window::fetch_script::{parse_poll_result, poll_script, start_script};
use cloudflare_window::home_guard::allows_home;
use cloudflare_window::page_address::is_public_page;
use tao::event_loop::EventLoopProxy;
use url::Url;

use crate::browser_view::BrowserView;
use crate::helper_events::HelperEvent;
use crate::outbox::Outbox;

/// How long an in-browser request may take.
const FETCH_TIME: Duration = Duration::from_secs(60);
/// Why a plugin does not get an answer that came from the viewer's own network.
pub(crate) const FROM_HOME: &str = "the site leads to the viewer's own network";

pub(crate) struct PageFetches {
    pending: HashMap<String, Instant>,
    proxy: EventLoopProxy<HelperEvent>,
    window: String,
    /// Names under which a computer in the viewer's own network has answered in this window.
    home: HashSet<String>,
}

impl PageFetches {
    pub(crate) fn new(proxy: EventLoopProxy<HelperEvent>, window: String) -> Self {
        Self {
            pending: HashMap::new(),
            proxy,
            window,
            home: HashSet::new(),
        }
    }

    /// Whether a browser fetch is waiting for its answer.
    pub(crate) fn is_busy(&self) -> bool {
        !self.pending.is_empty()
    }

    pub(crate) fn start(
        &mut self,
        view: &BrowserView,
        request: &FetchRequest,
    ) -> Result<(), String> {
        view.evaluate(&start_script(request), |_| {})?;
        self.pending
            .insert(request.id.clone(), Instant::now() + FETCH_TIME);
        Ok(())
    }

    pub(crate) fn poll(&mut self, view: &BrowserView, out: &Outbox) {
        let now = Instant::now();
        self.pending.retain(|id, deadline| {
            if *deadline <= now {
                out.fetch_result(
                    id,
                    &FetchOutcome::failed("the browser did not answer in time"),
                );
                return false;
            }
            Self::poll_one(view, &self.proxy, &self.window, id);
            true
        });
    }

    fn poll_one(view: &BrowserView, proxy: &EventLoopProxy<HelperEvent>, window: &str, id: &str) {
        let proxy = proxy.clone();
        let script = poll_script(id);
        let window = window.to_owned();
        let request_id = id.to_owned();
        if let Err(error) = view.evaluate(&script, move |raw| {
            if proxy
                .send_event(HelperEvent::Polled {
                    window: window.clone(),
                    id: request_id.clone(),
                    raw,
                })
                .is_err()
            {
                tracing::debug!("the helper closed before a browser fetch answered");
            }
        }) {
            tracing::debug!(%id, %error, "could not poll a browser fetch");
        }
    }

    /// A site's name can lead home after its check. The browser says so before the page has the
    /// answer, which then is not passed on.
    pub(crate) fn led_home(&mut self, name: String) {
        self.home.insert(name);
    }

    pub(crate) fn complete(&mut self, id: &str, raw: &str, out: &Outbox) {
        if let Some(result) = parse_poll_result(raw) {
            if self.pending.remove(id).is_some() {
                let result = without_home(result, &self.home);
                out.fetch_result(id, &result);
            }
        }
    }

    pub(crate) fn abandon(&mut self, out: &Outbox) {
        for (id, _) in self.pending.drain() {
            out.fetch_result(
                &id,
                &FetchOutcome::gone("the verified document is no longer available"),
            );
        }
    }
}

/// The answer, unless the address it came from in the end belongs to the viewer's own network.
fn without_home(result: FetchOutcome, home: &HashSet<String>) -> FetchOutcome {
    let FetchOutcome::Done { url, .. } = &result else {
        return result;
    };
    let is_public = Url::parse(url).is_ok_and(|url| {
        let name = url.host_str().unwrap_or_default();
        is_public_page(&url) && !home.contains(name)
    });
    if is_public || allows_home() {
        result
    } else {
        FetchOutcome::failed(FROM_HOME)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_answer_from_home_is_not_passed_on() {
        let done = |url: &str| FetchOutcome::Done {
            status: 200,
            url: url.to_owned(),
            headers: Vec::new(),
            body_base64: "eA==".to_owned(),
        };
        let home = HashSet::from(["turned.test".to_owned()]);
        let refused = FetchOutcome::failed(FROM_HOME);
        let site = done("https://site.test/api");
        assert_eq!(without_home(site.clone(), &home), site);
        for url in ["http://turned.test/admin", "http://192.168.1.1/", ""] {
            assert_eq!(without_home(done(url), &home), refused, "{url}");
        }
        let gone = FetchOutcome::gone("closed");
        assert_eq!(without_home(gone.clone(), &home), gone);
    }
}
