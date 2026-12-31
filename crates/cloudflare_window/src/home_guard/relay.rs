//! Carries the bytes between a browser and the site it reached, both ways at once.

use std::io;
use std::net::{Shutdown, TcpStream};
use std::sync::Arc;

use super::{spawn, Seat};

/// A connection both directions are carried over.
struct Way {
    browser: TcpStream,
    site: TcpStream,
    _seat: Seat,
}

/// Returns when the site has said all; the browser's side goes on until the browser is done.
///
/// The two threads share the connections and do not copy them: Windows may take a copy that is made
/// right after the connection for one that never came about, and then does not close it.
pub(super) fn join(browser: TcpStream, site: TcpStream, seat: Seat) -> io::Result<()> {
    browser.set_nodelay(true)?;
    site.set_nodelay(true)?;
    let way = Arc::new(Way {
        browser,
        site,
        _seat: seat,
    });
    let back = Arc::clone(&way);
    spawn("home-guard-back", move || {
        let _ended = io::copy(&mut &back.browser, &mut &back.site);
        // The browser is gone. The site is told so, and its own end is the end of the rest.
        if let Err(error) = back.site.shutdown(Shutdown::Write) {
            tracing::debug!(%error, "a site had closed its connection already");
        }
    })?;
    let said = io::copy(&mut &way.site, &mut &way.browser);
    let _closed = way.browser.shutdown(Shutdown::Write);
    said.map(drop)
}
