//! What a browser and its SOCKS5 proxy say to each other before a connection stands (RFC 1928).

use std::io::{self, Read, Write};
use std::net::{Ipv4Addr, Ipv6Addr};

const VERSION: u8 = 5;
const NO_PASSWORD: u8 = 0;
const NOTHING_FITS: u8 = 0xff;
const CONNECT: u8 = 1;
const IPV4: u8 = 1;
const NAME: u8 = 3;
const IPV6: u8 = 4;

/// Where the browser wants to go.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    /// A name or an address, the latter without brackets.
    pub host: String,
    /// Its port there.
    pub port: u16,
}

/// Why there is no connection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Refusal {
    /// It would lead to the viewer's own network.
    Home,
    /// Nobody answers there.
    Unreachable,
}

pub(super) fn read_target(browser: &mut (impl Read + Write)) -> io::Result<Target> {
    let [version, count] = read(browser)?;
    let mut ways = vec![0; usize::from(count)];
    browser.read_exact(&mut ways)?;
    if version != VERSION || !ways.contains(&NO_PASSWORD) {
        browser.write_all(&[VERSION, NOTHING_FITS])?;
        return Err(unknown("the greeting"));
    }
    browser.write_all(&[VERSION, NO_PASSWORD])?;
    let [version, command, _, kind] = read(browser)?;
    if version != VERSION || command != CONNECT {
        return Err(unknown("the command"));
    }
    let host = match kind {
        IPV4 => Ipv4Addr::from(read::<4>(browser)?).to_string(),
        IPV6 => Ipv6Addr::from(read::<16>(browser)?).to_string(),
        NAME => {
            let [length] = read(browser)?;
            let mut name = vec![0; usize::from(length)];
            browser.read_exact(&mut name)?;
            String::from_utf8(name).map_err(|_| unknown("the name"))?
        }
        _ => return Err(unknown("the kind of address")),
    };
    let port = u16::from_be_bytes(read(browser)?);
    Ok(Target { host, port })
}

pub(super) fn accept(browser: &mut impl Write) -> io::Result<()> {
    answer(browser, 0)
}

pub(super) fn refuse(browser: &mut impl Write, refusal: Refusal) -> io::Result<()> {
    let reason = match refusal {
        Refusal::Home => 2,
        Refusal::Unreachable => 4,
    };
    answer(browser, reason)
}

/// The address in the answer is of no use to a browser.
fn answer(browser: &mut impl Write, reason: u8) -> io::Result<()> {
    browser.write_all(&[VERSION, reason, 0, IPV4, 0, 0, 0, 0, 0, 0])
}

fn read<const N: usize>(from: &mut impl Read) -> io::Result<[u8; N]> {
    let mut bytes = [0; N];
    from.read_exact(&mut bytes)?;
    Ok(bytes)
}

fn unknown(what: &str) -> io::Error {
    let text = format!("a browser said something unknown to its proxy: {what}");
    io::Error::new(io::ErrorKind::InvalidData, text)
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Browser {
        says: io::Cursor<Vec<u8>>,
        hears: Vec<u8>,
    }

    impl Read for Browser {
        fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
            self.says.read(into)
        }
    }

    impl Write for Browser {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            self.hears.write(bytes)
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    fn ask(says: &[&[u8]]) -> (io::Result<Target>, Vec<u8>) {
        let says = io::Cursor::new(says.concat());
        let hears = Vec::new();
        let mut browser = Browser { says, hears };
        let target = read_target(&mut browser);
        (target, browser.hears)
    }

    #[test]
    fn names_and_addresses_are_read() {
        let port = &[0x1f, 0x90];
        let greeting = &[5, 1, 0];
        let mut v6 = [0; 16];
        v6[15] = 1;
        for (kind, address, host) in [
            (3, &b"\x09site.test"[..], "site.test"),
            (1, &[192, 168, 1, 1], "192.168.1.1"),
            (4, &v6, "::1"),
        ] {
            let (target, hears) = ask(&[greeting, &[5, 1, 0, kind], address, port]);
            let host = host.to_owned();
            assert_eq!(target.expect("a target"), Target { host, port: 8080 });
            assert_eq!(hears, [5, 0]);
        }
    }

    #[test]
    fn whatever_else_comes_opens_nothing() {
        for says in [
            &[&b"GET / HTTP/1.1\r\n\r\n"[..]][..],
            &[&[4, 1, 0, 80, 127, 0, 0, 1, 0]],
            &[&[5, 1, 2]],                                   // wants a password
            &[&[5, 1, 0], &[5, 2, 0, 1, 1, 1, 1, 1, 0, 80]], // wants to be called
            &[&[5, 1, 0], &[5, 3, 0, 1, 1, 1, 1, 1, 0, 80]], // wants to send packets
            &[&[5, 1, 0], &[5, 1, 0, 9, 1, 1, 1, 1, 0, 80]],
            &[&[5, 1, 0], &[5, 1, 0, 3, 2, 0xff, 0xfe, 0, 80]],
            &[&[5, 1, 0], &[5, 1, 0, 3, 200, b'a']],
            &[&[]],
        ] {
            assert!(ask(says).0.is_err(), "{says:?}");
        }
    }

    #[test]
    fn a_refusal_says_whether_it_was_forbidden() {
        let said = |refusal| {
            let mut hears = Vec::new();
            refuse(&mut hears, refusal).expect("written");
            hears.get(1).copied()
        };
        assert_eq!(said(Refusal::Home), Some(2));
        assert_eq!(said(Refusal::Unreachable), Some(4));
    }
}
