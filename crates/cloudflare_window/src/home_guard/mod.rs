//! The only way out for a browser that a plugin can steer: it hands every connection to this guard
//! (SOCKS5 on this computer), which looks the name up itself, refuses the viewer's own network and
//! connects to the very address it judged. So nothing gets by: not a frame, a worker or a WebSocket,
//! not a redirect, and not a name that leads elsewhere a moment later.
//!
//! What goes through is not read or changed; the browser speaks to the site as it always does, only
//! not over QUIC. A proxy the viewer has set in the system stays in use, behind the guard.

mod destination;
mod relay;
mod route;
mod socks;

use std::collections::VecDeque;
use std::io;
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

pub use destination::Names;
pub use route::{Proxy, Route};
pub use socks::Target;

use destination::reach;
use socks::Refusal;

/// Lets a browser of plugins reach this computer and its network, for tests with local pages. Never
/// set it otherwise. Plugins cannot: it belongs to the program that starts the browser.
const ALLOW_HOME: &str = "CS_PAGES_ALLOW_LOCAL";
/// Connections at a time; a browser has far fewer open to one proxy.
const MOST_CONNECTIONS: usize = 512;
/// How long the browser may take to say where it wants to go.
const HANDSHAKE: Duration = Duration::from_secs(10);
const PORT_TRIES: u16 = 4;
const PAUSE: Duration = Duration::from_millis(50);
/// Refused names that are remembered, to say why a page is not there.
const MOST_REFUSED: usize = 50;
/// Enough for a name lookup of the system, and little when there are many connections.
const STACK: usize = 256 * 1024;

/// Whether pages from this computer are allowed, for tests.
pub fn allows_home() -> bool {
    std::env::var_os(ALLOW_HOME).is_some()
}

/// What the guard has to know.
pub struct Rules {
    /// Lets everything through, for tests ([`allows_home`]).
    pub allow_home: bool,
    /// Names with an address of their own, for tests.
    pub names: Names,
    /// The ways out the system names for a site, the best one first. It may take its time: it is
    /// asked away from every other connection.
    pub find_routes: fn(&Target) -> Vec<Route>,
    /// How long to wait for that, and for the guard of a browser that is just closing. Where a
    /// proxy looks names up, also how long this computer may take to say what it knows of one.
    pub patience: Duration,
}

/// Runs until the program ends. Without it the browser gets no connection at all.
pub struct HomeGuard {
    port: u16,
    refused: Refused,
}

impl HomeGuard {
    /// `browser` is the folder of the browser that will use it.
    pub fn start(browser: &Path, rules: Rules) -> io::Result<Self> {
        let listener = listen(browser, rules.patience)?;
        let port = listener.local_addr()?.port();
        let refused = Refused::default();
        let door = Arc::new(Door {
            rules,
            refused: refused.clone(),
            open: AtomicUsize::new(0),
        });
        spawn("home-guard", move || serve(&listener, &door))?;
        Ok(Self { port, refused })
    }

    /// The address a browser is given as its proxy.
    pub fn address(&self) -> String {
        format!("socks5://127.0.0.1:{}", self.port)
    }

    /// Makes Chromium send everything here, also what it would ask this computer itself; calls
    /// between browsers (WebRTC) do not go around it.
    pub fn browser_switches(&self) -> String {
        format!(
            "--proxy-server={} --proxy-bypass-list=<-loopback> \
             --webrtc-ip-handling-policy=disable_non_proxied_udp",
            self.address()
        )
    }

    /// Whether this name was refused lately because it leads to the viewer's own network.
    pub fn has_refused(&self, host: &str) -> bool {
        self.refused.contains(host)
    }
}

/// Whether this name leads to the viewer's own network now. Asks the system, which may take a while.
pub fn leads_home(host: &str, port: u16) -> bool {
    let host = host.trim_start_matches('[').trim_end_matches(']');
    let target = Target {
        host: host.to_owned(),
        port,
    };
    destination::leads_home(&target)
}

struct Door {
    rules: Rules,
    refused: Refused,
    open: AtomicUsize,
}

/// One connection's place; it is free again when both directions have ended.
struct Seat(Arc<Door>);

impl Seat {
    fn take(door: &Arc<Door>) -> Option<Self> {
        let before = door.open.fetch_add(1, Ordering::SeqCst);
        let seat = Self(Arc::clone(door)); // gives the place back also when there is none
        (before < MOST_CONNECTIONS).then_some(seat)
    }
}

impl Drop for Seat {
    fn drop(&mut self) {
        self.0.open.fetch_sub(1, Ordering::SeqCst);
    }
}

fn serve(listener: &TcpListener, door: &Arc<Door>) {
    for browser in listener.incoming() {
        let Ok(browser) = browser else {
            std::thread::sleep(PAUSE);
            continue;
        };
        let Some(seat) = Seat::take(door) else {
            tracing::warn!("a browser of plugins has too many connections open");
            continue;
        };
        let started = spawn("home-guard-way", move || {
            if let Err(error) = carry(browser, seat) {
                tracing::debug!(%error, "a connection of a plugin's browser ended");
            }
        });
        if let Err(error) = started {
            tracing::warn!(%error, "no thread for a connection of a plugin's browser");
        }
    }
}

fn carry(mut browser: TcpStream, seat: Seat) -> io::Result<()> {
    browser.set_read_timeout(Some(HANDSHAKE))?;
    let target = socks::read_target(&mut browser)?;
    match reach(&target, &seat.0.rules) {
        Ok(site) => {
            socks::accept(&mut browser)?;
            browser.set_read_timeout(None)?;
            relay::join(browser, site, seat)
        }
        Err(refusal) => {
            if refusal == Refusal::Home {
                seat.0.refused.add(&target.host);
            }
            socks::refuse(&mut browser, refusal)
        }
    }
}

fn spawn(name: &str, work: impl FnOnce() + Send + 'static) -> io::Result<()> {
    let thread = std::thread::Builder::new().name(name.to_owned());
    thread.stack_size(STACK).spawn(work).map(drop)
}

/// A port that is the same every time for one browser folder: a browser that is still closing takes
/// a new window only if it is started with the same switches.
fn listen(browser: &Path, patience: Duration) -> io::Result<TcpListener> {
    let folder = browser.to_string_lossy();
    let hash = folder.bytes().fold(0x811c_9dc5_u32, |hash, byte| {
        (hash ^ u32::from(byte)).wrapping_mul(0x0100_0193)
    });
    let first = 20_000 + u16::try_from(hash % 10_000).unwrap_or(0);
    let end = Instant::now() + patience;
    for port in (0..PORT_TRIES).map(|n| first + n * 2_503) {
        loop {
            match TcpListener::bind((Ipv4Addr::LOCALHOST, port)) {
                Ok(listener) => return Ok(listener),
                // Most likely the guard of the browser before this one, which is closing.
                Err(error) if error.kind() == io::ErrorKind::AddrInUse && Instant::now() < end => {
                    std::thread::sleep(PAUSE);
                }
                Err(_) => break,
            }
        }
    }
    TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
}

/// Names that were refused lately, written by the connections and read by the pages.
#[derive(Clone, Default)]
struct Refused(Arc<Mutex<VecDeque<String>>>);

impl Refused {
    fn add(&self, host: &str) {
        tracing::info!("a plugin's page was kept out of the viewer's own network");
        let host = host.to_ascii_lowercase();
        let mut names = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        names.retain(|name| *name != host);
        if names.len() >= MOST_REFUSED {
            names.pop_front();
        }
        names.push_back(host);
    }

    fn contains(&self, host: &str) -> bool {
        let names = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let host = host.trim_start_matches('[').trim_end_matches(']');
        names.iter().any(|name| name.eq_ignore_ascii_case(host))
    }
}

#[cfg(test)]
#[path = "guard_tests.rs"]
mod tests;
