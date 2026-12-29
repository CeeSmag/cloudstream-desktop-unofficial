//! Which addresses may be asked. The first one always belongs to the site; where it sends the app
//! on to has to be an HTTPS address of a public computer, so an answer cannot make the app call the
//! router or something else in the viewer's home.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

/// Names that lead into the own network.
const HOME_ENDINGS: [&str; 7] = [
    "localhost",
    "local",
    "lan",
    "home",
    "internal",
    "intranet",
    "home.arpa",
];

/// Whether a redirect may lead to `address`: HTTPS, the usual port, no user name, a public host.
/// Where the name leads is checked again when it is looked up ([`is_public`]).
pub(crate) fn is_public_https(address: &str) -> bool {
    let Some(rest) = address.strip_prefix("https://") else {
        return false;
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    if authority.contains('@') || !address.bytes().all(|byte| byte.is_ascii_graphic()) {
        return false;
    }
    let host = authority.strip_suffix(":443").unwrap_or(authority);
    if let Some(inside) = host
        .strip_prefix('[')
        .and_then(|host| host.strip_suffix(']'))
    {
        return inside.parse().is_ok_and(|ip| is_public(IpAddr::V6(ip)));
    }
    match host.parse::<Ipv4Addr>() {
        Ok(ip) => is_public(IpAddr::V4(ip)),
        Err(_) => !host.contains(':') && is_public_name(host),
    }
}

fn is_public_name(host: &str) -> bool {
    let host = host.trim_end_matches('.').to_ascii_lowercase();
    let is_home = HOME_ENDINGS.iter().any(|ending| {
        host.strip_suffix(ending)
            .is_some_and(|before| before.is_empty() || before.ends_with('.'))
    });
    // Other ways to write an IP address ("0x7f.1", "2130706433") end in a number.
    let ends_in_a_name = host
        .rsplit('.')
        .next()
        .is_some_and(|last| last.starts_with(|c: char| c.is_ascii_alphabetic()));
    host.contains('.') && !is_home && ends_in_a_name
}

/// Whether `ip` is a computer on the internet, not one at home.
pub(crate) fn is_public(ip: IpAddr) -> bool {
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
    let [first, ..] = ip.segments();
    let is_unique_local = first & 0xfe00 == 0xfc00;
    let is_link_local = first & 0xffc0 == 0xfe80;
    !(ip.is_loopback()
        || ip.is_unspecified()
        || ip.is_multicast()
        || is_unique_local
        || is_link_local)
}

/// `text` as one value of an address's query.
pub(crate) fn encoded(text: &str) -> String {
    let mut encoded = String::with_capacity(text.len());
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            encoded.push(char::from(byte));
        } else {
            encoded.push_str(&format!("%{byte:02X}"));
        }
    }
    encoded
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn is_public_https_ordinary_file_hosts_are_allowed() {
        for address in [
            "https://files.sub.test/get/abc",
            "https://files.sub.test:443/get/abc?x=1",
            "https://93.184.216.34/file",
            "https://[2606:2800:220:1::1]/file",
        ] {
            assert!(is_public_https(address), "{address}");
        }
    }

    #[test]
    fn is_public_https_anything_at_home_or_unencrypted_is_refused() {
        for address in [
            "http://files.sub.test/get/abc",
            "ftp://files.sub.test/",
            "https://localhost/",
            "https://router.lan/",
            "https://printer.local./",
            "https://nas/",
            "https://127.0.0.1/",
            "https://192.168.1.1/",
            "https://10.0.0.8:443/",
            "https://100.64.0.1/",
            "https://169.254.169.254/latest",
            "https://[::1]/",
            "https://[fd00::1]/",
            "https://[::ffff:127.0.0.1]/",
            "https://2130706433/",
            "https://0x7f.0.0.1/",
            "https://127.1/",
            "https://files.sub.test:8443/",
            "https://user@files.sub.test/",
            "https://files.sub.test\\@127.0.0.1/",
            "https://files.sub.test/a b",
            "https:///nothing",
            "",
        ] {
            assert!(!is_public_https(address), "{address}");
        }
    }

    #[test]
    fn encoded_nothing_can_end_the_value() {
        assert_eq!(encoded("Tom & Sample?"), "Tom%20%26%20Sample%3F");
        assert_eq!(encoded("a/b#c=d+e%"), "a%2Fb%23c%3Dd%2Be%25");
        assert_eq!(encoded("مثال"), "%D9%85%D8%AB%D8%A7%D9%84");
    }
}
