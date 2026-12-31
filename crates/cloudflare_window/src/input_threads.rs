//! Threads that turn stdin lines and new fetch files into events for the loop.

use std::collections::HashSet;
use std::io::BufRead;
use std::time::{Duration, Instant};

use cloudflare_bridge::{
    parse_command, pending_fetches, write_fetch_result, ExchangeFolders, FetchOutcome, FetchRequest,
};
use cloudflare_window::home_guard::{allows_home, leads_home};
use tao::event_loop::EventLoopProxy;
use url::Url;

use crate::helper_events::HelperEvent;
use crate::page_fetches::FROM_HOME;

/// How often the exchange folder is looked at for browser fetches when quiet.
const FETCH_POLL_IDLE: Duration = Duration::from_millis(150);
/// Shorter poll interval right after a fetch arrives, keeping bursts on `browserOnly` sites fast.
const FETCH_POLL_ACTIVE: Duration = Duration::from_millis(25);
/// How long to stay on the fast poll cadence after seeing a fetch request.
const FETCH_ACTIVE_WINDOW: Duration = Duration::from_secs(2);

/// Starts the stdin reader and the fetch-file watcher.
pub(crate) fn start_input_threads(proxy: &EventLoopProxy<HelperEvent>, exchange: ExchangeFolders) {
    let commands = proxy.clone();
    let reader = std::thread::Builder::new()
        .name("helper-stdin".into())
        .spawn(move || read_commands(&commands));
    let fetches = proxy.clone();
    let watcher = std::thread::Builder::new()
        .name("helper-fetches".into())
        .spawn(move || watch_fetches(&fetches, &exchange));
    if let Err(error) = reader.and(watcher) {
        tracing::error!(%error, "could not start the helper's input threads");
    }
}

fn read_commands(proxy: &EventLoopProxy<HelperEvent>) {
    for line in std::io::stdin().lock().lines() {
        let Ok(line) = line else {
            break;
        };
        match parse_command(&line) {
            Some(command) => {
                if proxy.send_event(HelperEvent::Command(command)).is_err() {
                    return;
                }
            }
            None => tracing::warn!("ignored a line the helper does not understand"),
        }
    }
    let _closing = proxy.send_event(HelperEvent::InputClosed);
}

fn watch_fetches(proxy: &EventLoopProxy<HelperEvent>, exchange: &ExchangeFolders) {
    let mut seen = HashSet::new();
    let mut active_until: Option<Instant> = None;
    loop {
        let batch = pending_fetches(exchange, &mut seen);
        if !batch.is_empty() {
            active_until = Some(Instant::now() + FETCH_ACTIVE_WINDOW);
        }
        for request in batch {
            let (proxy, exchange) = (proxy.clone(), exchange.clone());
            // Finding out where a name leads may take a while, which must not hold up the others.
            let passed_on = std::thread::Builder::new()
                .name("helper-fetch".into())
                .spawn(move || pass_on(request, &proxy, &exchange));
            if let Err(error) = passed_on {
                tracing::warn!(%error, "a browser fetch could not be looked at");
            }
        }
        std::thread::sleep(fetch_poll_delay(Instant::now(), active_until));
    }
}

/// Hands the request to the site's window, unless the name leads to the viewer's own network by now:
/// then nothing is sent there at all.
fn pass_on(request: FetchRequest, proxy: &EventLoopProxy<HelperEvent>, exchange: &ExchangeFolders) {
    let url = Url::parse(&request.url).ok();
    let site = url.as_ref().and_then(|url| {
        let port = url.port_or_known_default()?;
        Some((url.host_str()?, port))
    });
    if !allows_home() && site.is_none_or(|(host, port)| leads_home(host, port)) {
        let refused = FetchOutcome::failed(FROM_HOME);
        if let Err(error) = write_fetch_result(exchange, &request.id, &refused) {
            tracing::warn!(%error, "could not refuse a browser fetch");
        }
    } else if proxy.send_event(HelperEvent::Fetch(request)).is_err() {
        tracing::debug!("the helper closed before a browser fetch began");
    }
}

fn fetch_poll_delay(now: Instant, active_until: Option<Instant>) -> Duration {
    if active_until.is_some_and(|until| now < until) {
        FETCH_POLL_ACTIVE
    } else {
        FETCH_POLL_IDLE
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fetch_poll_delay_uses_active_cadence_strictly_before_deadline() {
        let now = Instant::now();
        assert_eq!(fetch_poll_delay(now, None), FETCH_POLL_IDLE);
        assert_eq!(
            fetch_poll_delay(now, Some(now + Duration::from_millis(1))),
            FETCH_POLL_ACTIVE
        );
        assert_eq!(fetch_poll_delay(now, Some(now)), FETCH_POLL_IDLE);
    }
}
