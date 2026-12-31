//! Which computer a name leads to, whether it may be asked, and the connection to that very one.

use std::io;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpStream, ToSocketAddrs, UdpSocket};
use std::sync::mpsc;
use std::time::Duration;

use url::Host;

use super::route::{find_routes, Route};
use super::socks::{Refusal, Target};
use super::{spawn, Rules};
use crate::page_address::{is_public, is_public_name};

/// How long each address of a site is given, round after round: a computer that does not answer
/// holds the others up only a little, and a slow line still gets its turn.
const PATIENCE: [Duration; 3] = [
    Duration::from_millis(300),
    Duration::from_secs(2),
    Duration::from_secs(15),
];

/// How long the system may take to look a name up; it gives up by itself long before.
const LOOK_UP: Duration = Duration::from_secs(30);

/// Names with an address of their own, for tests: `MAP` rules as Chromium's `--host-resolver-rules`
/// has them. The guard looks names up in the browser's place, so it has to know them.
#[derive(Debug, Default, Clone)]
pub struct Names(Vec<(String, IpAddr)>);

impl Names {
    /// Reads them from the browser's switches; without any there are none.
    pub fn from_switches(switches: &str) -> Self {
        let rules = switches.split("--host-resolver-rules=").nth(1);
        let rules = rules.map(|rest| match rest.strip_prefix('"') {
            Some(quoted) => quoted.split('"').next().unwrap_or_default(),
            None => rest.split_whitespace().next().unwrap_or_default(),
        });
        let read = |rule: &str| {
            let mut words = rule.split_whitespace();
            let (word, name, address) = (words.next()?, words.next()?, words.next()?);
            let address = address.parse().ok()?;
            (word == "MAP").then(|| (name.to_ascii_lowercase(), address))
        };
        Self(
            rules
                .unwrap_or_default()
                .split(',')
                .filter_map(read)
                .collect(),
        )
    }

    fn find(&self, host: &str) -> Option<IpAddr> {
        let is_it = |(name, _): &&(String, IpAddr)| name.eq_ignore_ascii_case(host);
        self.0.iter().find(is_it).map(|(_, address)| *address)
    }
}

/// Connects to the site, if none of its addresses is in the viewer's own network.
pub(super) fn reach(target: &Target, rules: &Rules) -> Result<TcpStream, Refusal> {
    if !rules.allow_home && !may_be_a_site(target) {
        return Err(Refusal::Home);
    }
    let found = look_up_aside(target, &rules.names);
    let routes = find_routes(target, rules);
    // A proxy looks the name up itself, also one that nobody here knows; what is known here by then
    // still counts.
    let is_straight = routes.iter().all(|route| *route == Route::Direct);
    let patience = if is_straight { LOOK_UP } else { rules.patience };
    let addresses = found.recv_timeout(patience).unwrap_or_default();
    if !rules.allow_home && lead_home(&addresses) {
        return Err(Refusal::Home);
    }
    for route in routes {
        let stream = match route {
            Route::Direct => connect(&addresses),
            Route::Through(proxy) => proxy.connect(target),
        };
        match stream {
            Ok(stream) => return Ok(stream),
            Err(error) => tracing::debug!(%error, "a site did not answer a plugin's browser"),
        }
    }
    Err(Refusal::Unreachable)
}

/// Whether the name leads to the viewer's own network now, as far as this computer can tell.
pub(super) fn leads_home(target: &Target) -> bool {
    !may_be_a_site(target) || lead_home(&look_up(target, &Names::default()))
}

/// Whether this is a name or an address on the internet by its looks.
fn may_be_a_site(target: &Target) -> bool {
    match (read_address(&target.host), Host::parse(&target.host)) {
        (Some(address), _) => is_public(address),
        (_, Ok(Host::Domain(name))) => is_public_name(&name),
        _ => false,
    }
}

/// One of several is enough: which one is asked is a matter of who answers first.
fn lead_home(addresses: &[SocketAddr]) -> bool {
    addresses.iter().any(|address| is_home(address.ip()))
}

/// An address, also written as a browser would take it (`0x7f.1`), so that nobody behind the guard
/// reads another one in it.
fn read_address(host: &str) -> Option<IpAddr> {
    match (host.parse(), Host::parse(host)) {
        (Ok(address), _) => Some(address),
        (_, Ok(Host::Ipv4(address))) => Some(address.into()),
        _ => None,
    }
}

fn look_up_aside(target: &Target, names: &Names) -> mpsc::Receiver<Vec<SocketAddr>> {
    let (tell, told) = mpsc::channel();
    let (target, names) = (target.clone(), names.clone());
    let asked = spawn("home-guard-name", move || {
        let _nobody_waits = tell.send(look_up(&target, &names));
    });
    if let Err(error) = asked {
        tracing::warn!(%error, "no thread to look a name up");
    }
    told
}

/// The addresses of the site; none if nobody here knows it.
fn look_up(target: &Target, names: &Names) -> Vec<SocketAddr> {
    if let Some(address) = read_address(&target.host).or_else(|| names.find(&target.host)) {
        return vec![SocketAddr::new(address, target.port)];
    }
    let found = (target.host.as_str(), target.port).to_socket_addrs();
    found.map(Iterator::collect).unwrap_or_default()
}

fn is_home(ip: IpAddr) -> bool {
    !is_public(ip) || is_beside_us(ip)
}

/// Whether this is the viewer's computer itself or, with IPv6, one next to it: there every device at
/// home has an address that is public by its looks. Sends nothing; it only asks which own address
/// the system would use.
fn is_beside_us(ip: IpAddr) -> bool {
    let any: IpAddr = match ip {
        IpAddr::V4(_) => Ipv4Addr::UNSPECIFIED.into(),
        IpAddr::V6(_) => std::net::Ipv6Addr::UNSPECIFIED.into(),
    };
    let own = UdpSocket::bind((any, 0)).and_then(|socket| {
        socket.connect((ip, 9))?;
        socket.local_addr()
    });
    own.is_ok_and(|own| is_neighbour(own.ip(), ip))
}

fn is_neighbour(own: IpAddr, other: IpAddr) -> bool {
    match (own, other) {
        (IpAddr::V6(own), IpAddr::V6(other)) => {
            let network = |ip: std::net::Ipv6Addr| u128::from(ip) >> 64;
            network(own) == network(other)
        }
        _ => own == other,
    }
}

fn connect(addresses: &[SocketAddr]) -> io::Result<TcpStream> {
    let mut last = io::Error::new(io::ErrorKind::NotFound, "nobody knows this name");
    for patience in PATIENCE {
        for address in addresses {
            match TcpStream::connect_timeout(address, patience) {
                Ok(stream) => return Ok(stream),
                Err(error) => last = error,
            }
        }
        if last.kind() != io::ErrorKind::TimedOut {
            break; // refused by all: asking again brings nothing
        }
    }
    Err(last)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn target(host: &str) -> Target {
        let host = host.to_owned();
        Target { host, port: 80 }
    }

    #[test]
    fn a_name_for_tests_is_read_from_the_browsers_switches() {
        let names = Names::from_switches(
            "--x --host-resolver-rules=\"MAP Shop.example 127.0.0.1, MAP b.test ::1,EXCLUDE c\" --y",
        );
        assert_eq!(names.find("shop.EXAMPLE"), "127.0.0.1".parse().ok());
        assert_eq!(names.find("b.test"), "::1".parse().ok());
        assert_eq!(names.find("c"), None);
        assert!(Names::from_switches("--host-resolver-rules=nonsense --z")
            .0
            .is_empty());
        assert!(Names::from_switches("").0.is_empty());
    }

    #[test]
    fn nothing_that_leads_home_is_reached_however_it_is_written() {
        let names = Names::from_switches(
            "--host-resolver-rules=\"MAP shop.test 192.168.1.1,MAP six.test ::ffff:10.0.0.1\"",
        );
        for host in [
            "127.0.0.1",
            "0.0.0.0",
            "10.1.2.3",
            "192.168.1.1",
            "169.254.169.254",
            "::1",
            "::",
            "fe80::1",
            "fd00::1",
            "::ffff:127.0.0.1",
            "64:ff9b::c0a8:101",
            "localhost",
            "x.localhost",
            "router",
            "nas.local",
            "0x7f.1",
            "2130706433",
            "0300.0250.1.1",
            "127.0.0.1.",
            "site.test\r\nHost: x",
            "",
            "shop.test",
            "six.test",
        ] {
            let site = target(host);
            let is_home = !may_be_a_site(&site) || lead_home(&look_up(&site, &names));
            assert!(is_home, "{host}");
        }
    }

    #[test]
    fn addresses_on_the_internet_are_fine() {
        for host in ["93.184.216.34", "2606:2800:220:1::1"] {
            assert!(!leads_home(&target(host)), "{host}");
        }
    }

    #[test]
    fn a_neighbour_has_a_public_address_by_its_looks_only() {
        let ip = |text: &str| text.parse::<IpAddr>().expect("an address");
        assert!(is_neighbour(ip("2001:db8:1:2::5"), ip("2001:db8:1:2::1")));
        assert!(!is_neighbour(ip("2001:db8:1:2::5"), ip("2001:db8:1:3::1")));
        assert!(is_neighbour(ip("93.184.216.34"), ip("93.184.216.34")));
        assert!(!is_neighbour(ip("93.184.216.34"), ip("93.184.216.35")));
        assert!(!is_neighbour(ip("::1"), ip("93.184.216.34")));
    }
}
