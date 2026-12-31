//! Which addresses a plugin's web pages may have. A plugin reads what its pages show, so they must
//! not reach the viewer's own computer and home network, as with every other request of a plugin.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use url::{Host, Url};

/// Names that networks at home and in offices give their own devices.
const LOCAL_ENDINGS: [&str; 7] = [
    "localhost",
    "local",
    "localdomain",
    "internal",
    "intranet",
    "lan",
    "home.arpa",
];

/// Whether a page may be loaded from this address, as far as the address itself tells.
pub fn is_public_page(url: &Url) -> bool {
    if !matches!(url.scheme(), "http" | "https") {
        return false;
    }
    match url.host() {
        Some(Host::Ipv4(ip)) => is_public(IpAddr::V4(ip)),
        Some(Host::Ipv6(ip)) => is_public(IpAddr::V6(ip)),
        Some(Host::Domain(name)) => is_public_name(name),
        None => false,
    }
}

/// Whether this may be the name of a site on the internet, as far as the name itself tells.
pub fn is_public_name(name: &str) -> bool {
    let name = name.trim_end_matches('.').to_ascii_lowercase();
    let is_local = LOCAL_ENDINGS.iter().any(|ending| {
        name.strip_suffix(ending)
            .is_some_and(|rest| rest.is_empty() || rest.ends_with('.'))
    });
    name.contains('.') && !is_local
}

/// Whether the page at `url` came from a computer in the viewer's own network: a public name may
/// lead there too. An answer from another port came through a proxy, whose address says nothing.
pub fn came_from_home(url: &Url, remote_ip: &str, remote_port: u16) -> bool {
    let ip = remote_ip.trim_start_matches('[').trim_end_matches(']');
    let Ok(ip) = ip.parse::<IpAddr>() else {
        return false; // not told
    };
    url.port_or_known_default() == Some(remote_port) && !is_public(ip)
}

/// Whether this is an address of a computer on the internet.
pub fn is_public(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => is_public_v4(ip),
        IpAddr::V6(ip) => is_public_v6(ip),
    }
}

fn is_public_v4(ip: Ipv4Addr) -> bool {
    let [first, second, ..] = ip.octets();
    // Addresses a provider shares among its customers; routers answer on some of them.
    let is_shared = first == 100 && (64..128).contains(&second);
    !(ip.is_private()
        || ip.is_loopback()
        || ip.is_link_local()
        || ip.is_broadcast()
        || ip.is_multicast()
        || first == 0
        || is_shared)
}

fn is_public_v6(ip: Ipv6Addr) -> bool {
    if let Some(inner) = ip.to_ipv4_mapped() {
        return is_public_v4(inner);
    }
    let [first, second, third, .., high, low] = ip.segments();
    // These carry an old address inside, for networks that translate between the two.
    let inner = match (first, second) {
        (0x64, 0xff9b) => Some((high, low)),
        (0x2002, _) => Some((second, third)),
        _ => None,
    };
    if let Some((high, low)) = inner {
        return is_public_v4(Ipv4Addr::from((u32::from(high) << 16) | u32::from(low)));
    }
    let is_unique_local = first & 0xfe00 == 0xfc00;
    // The second half was for whole sites, before there were unique local addresses.
    let is_link_local = first & 0xff80 == 0xfe80;
    !(ip.is_loopback()
        || ip.is_unspecified()
        || ip.is_multicast()
        || is_unique_local
        || is_link_local)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn url(text: &str) -> Url {
        Url::parse(text).expect("an address")
    }

    #[test]
    fn sites_on_the_internet_are_allowed() {
        for address in [
            "https://site.test/login",
            "http://www.site.test:8080/",
            "https://93.184.216.34/",
            "https://[2606:2800:220:1::1]/",
            "https://[64:ff9b::93.184.216.34]/",
            "https://notlocalhost.test/",
            "https://mylan.test/",
        ] {
            assert!(is_public_page(&url(address)), "{address}");
        }
    }

    #[test]
    fn the_viewers_own_network_is_not() {
        for address in [
            "http://localhost:8080/",
            "http://app.localhost/",
            "http://LOCALHOST./",
            "http://router/",
            "http://printer.local/",
            "http://box.lan/",
            "http://nas.home.arpa/",
            "http://127.0.0.1/",
            "http://127.1/",
            "http://2130706433/",
            "http://0x7f.0.0.1/",
            "http://0.0.0.0/",
            "http://10.0.0.1/",
            "http://172.16.0.1/",
            "http://192.168.1.1/",
            "http://169.254.169.254/",
            "http://100.64.0.1/",
            "http://255.255.255.255/",
            "http://224.0.0.1/",
            "http://[::1]/",
            "http://[::]/",
            "http://[fe80::1]/",
            "http://[fd00::1]/",
            "http://[fec0::1]/",
            "http://[64:ff9b::192.168.1.1]/",
            "http://[2002:c0a8:101::1]/",
            "http://[ff02::1]/",
            "http://[::ffff:192.168.1.1]/",
        ] {
            assert!(!is_public_page(&url(address)), "{address}");
        }
    }

    #[test]
    fn only_web_addresses_are_pages() {
        for address in [
            "file:///c:/secret.txt",
            "app://callback?code=1",
            "javascript:alert(1)",
            "about:blank",
            "data:text/html,hi",
            "ftp://site.test/",
        ] {
            assert!(!is_public_page(&url(address)), "{address}");
        }
    }

    #[test]
    fn a_public_name_that_leads_home_is_noticed() {
        let page = url("http://site.test/");
        assert!(came_from_home(&page, "192.168.1.1", 80));
        assert!(came_from_home(&page, "127.0.0.1", 80));
        assert!(came_from_home(&page, "[::1]", 80));
        assert!(came_from_home(&url("http://site.test:81/"), "10.0.0.1", 81));
        assert!(came_from_home(&url("https://site.test/"), "10.0.0.1", 443));
        assert!(!came_from_home(&page, "93.184.216.34", 80));
    }

    #[test]
    fn a_proxy_at_home_is_fine_and_without_an_address_nothing_is_known() {
        let page = url("https://site.test/");
        assert!(!came_from_home(&page, "127.0.0.1", 7890));
        assert!(!came_from_home(&page, "192.168.1.2", 3128));
        assert!(!came_from_home(&page, "", 0));
    }
}
