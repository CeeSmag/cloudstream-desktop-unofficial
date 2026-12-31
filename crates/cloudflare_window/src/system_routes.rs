//! The way out that the system names for a site: the proxy the viewer has typed in, the one a setup
//! script names, or the one the system found by itself. Asked by `home_guard`, which waits a while.

use std::io;
use std::path::Path;
use std::time::Duration;

use cloudflare_window::home_guard::{allows_home, HomeGuard, Names, Proxy, Route, Rules, Target};
use cloudflare_window::webview_memory::EXTRA_ARGUMENTS_VARIABLE;

/// Longer than a proxy's setup script usually takes to load, and than a browser takes to close.
const PATIENCE: Duration = Duration::from_secs(4);

/// Starts the guard of the browser in this folder. Such a browser is not to be opened without it.
pub(crate) fn guard_browser(folder: &Path) -> io::Result<HomeGuard> {
    let switches = std::env::var(EXTRA_ARGUMENTS_VARIABLE).unwrap_or_default();
    let rules = Rules {
        allow_home: allows_home(),
        names: Names::from_switches(&switches),
        find_routes,
        patience: PATIENCE,
    };
    HomeGuard::start(folder, rules)
}

fn find_routes(target: &Target) -> Vec<Route> {
    let switches = std::env::var(EXTRA_ARGUMENTS_VARIABLE).unwrap_or_default();
    if let Some(proxy) = proxy_for_tests(&switches) {
        return vec![Route::Through(proxy)];
    }
    let scheme = if target.port == 443 { "https" } else { "http" };
    let host = if target.host.contains(':') {
        format!("[{}]", target.host)
    } else {
        target.host.clone()
    };
    let site = format!("{scheme}://{host}:{}/", target.port);
    platform::ask(&site).unwrap_or_else(|error| {
        tracing::warn!(%error, "the system did not say whether a proxy is set; going straight");
        vec![Route::Direct]
    })
}

/// A proxy among the browser's extra switches, which only tests set, stands for the viewer's. The
/// browser itself does not follow it: the guard's own switch comes later and counts.
fn proxy_for_tests(switches: &str) -> Option<Proxy> {
    let mut words = switches.split_whitespace();
    let address = words.find_map(|word| word.strip_prefix("--proxy-server="))?;
    Proxy::read(&format!("http://{address}"))
}

/// Proxies this program does not speak to are left out. If no other way is left there is none: a
/// viewer who set a proxy may not want to be seen without it.
fn routes(proxies: impl IntoIterator<Item = String>, goes_straight: bool) -> Vec<Route> {
    let proxy = |address: String| {
        let proxy = Proxy::read(&address);
        if proxy.is_none() {
            tracing::warn!("a proxy is set of a kind that pages of plugins cannot use");
        }
        proxy.map(Route::Through)
    };
    let straight = goes_straight.then_some(Route::Direct);
    proxies
        .into_iter()
        .filter_map(proxy)
        .chain(straight)
        .collect()
}

#[cfg(windows)]
mod platform {
    use windows::core::{Result, HSTRING};
    use windows::Foundation::Uri;
    use windows::Networking::Connectivity::NetworkInformation;

    use super::{routes, Route};

    pub(super) fn ask(site: &str) -> Result<Vec<Route>> {
        let site = Uri::CreateUri(&HSTRING::from(site))?;
        let found = NetworkInformation::GetProxyConfigurationAsync(&site)?.join();
        let Ok(found) = found else {
            return Ok(vec![Route::Direct]); // none is set
        };
        let mut proxies = Vec::new();
        for proxy in found.ProxyUris()? {
            proxies.push(proxy.AbsoluteUri()?.to_string());
        }
        Ok(routes(proxies, found.CanConnectDirectly()?))
    }
}

#[cfg(target_os = "linux")]
mod platform {
    use gtk::gio::{prelude::*, Cancellable, ProxyResolver};

    use super::{routes, Route};

    pub(super) fn ask(site: &str) -> Result<Vec<Route>, gtk::glib::Error> {
        let found = ProxyResolver::default().lookup(site, Cancellable::NONE)?;
        let is_none = |way: &str| way.starts_with("direct:");
        let goes_straight = found.iter().any(|way| is_none(way));
        let proxies = found.iter().filter(|way| !is_none(way));
        Ok(routes(proxies.map(ToString::to_string), goes_straight))
    }
}

#[cfg(not(any(windows, target_os = "linux")))]
mod platform {
    use super::Route;

    pub(super) fn ask(_: &str) -> Result<Vec<Route>, std::fmt::Error> {
        Ok(vec![Route::Direct])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_proxy_comes_before_the_straight_way() {
        let proxy = || Proxy::read("http://127.0.0.1:7890").expect("a proxy");
        let named = || ["http://127.0.0.1:7890/".to_owned()];
        assert_eq!(routes([], true), [Route::Direct]);
        assert_eq!(routes(named(), false), [Route::Through(proxy())]);
        assert_eq!(
            routes(named(), true),
            [Route::Through(proxy()), Route::Direct]
        );
        assert!(routes(["socks://127.0.0.1:1080".to_owned()], false).is_empty());
    }

    #[test]
    fn tests_name_a_proxy_in_the_browsers_switches() {
        let proxy = Proxy::read("http://127.0.0.1:8080");
        assert!(proxy.is_some());
        assert_eq!(
            proxy_for_tests("--x --proxy-server=127.0.0.1:8080 --y"),
            proxy
        );
        assert_eq!(proxy_for_tests("--x"), None);
    }

    #[test]
    fn the_system_always_names_a_way() {
        for (host, port) in [
            ("site.test", 443),
            ("93.184.216.34", 80),
            ("2606:2800::1", 443),
        ] {
            let host = host.to_owned();
            assert!(!find_routes(&Target { host, port }).is_empty());
        }
    }
}
