//! Threads that turn stdin lines and new fetch files into events for the loop.

use std::collections::HashSet;
use std::io::BufRead;
use std::time::{Duration, Instant};

use cloudflare_bridge::{parse_command, pending_fetches, ExchangeFolders};
use tao::event_loop::EventLoopProxy;

use crate::helper_events::HelperEvent;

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
            if proxy.send_event(HelperEvent::Fetch(request)).is_err() {
                return;
            }
        }
        std::thread::sleep(fetch_poll_delay(Instant::now(), active_until));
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
