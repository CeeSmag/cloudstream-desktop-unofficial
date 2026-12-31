//! How a site is reached: straight, or through a proxy the viewer has set in the system.

use std::io::{self, Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::sync::mpsc;
use std::time::Duration;

use url::Url;

use super::socks::Target;
use super::{spawn, Rules};

/// How long the viewer's proxy may take to reach the site.
const PATIENCE: Duration = Duration::from_secs(20);
/// An answer of a proxy longer than this is none.
const MOST_ANSWER: usize = 8 * 1024;

/// One way out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Route {
    /// Straight to the address that was judged.
    Direct,
    /// Through the viewer's proxy, which looks the name up itself.
    Through(Proxy),
}

/// The ways out for a site that was judged already. Asked for aside, so that a system that does not
/// answer holds up this one connection only, and not for long: a setup script or the automatic
/// detection of a proxy may hang. Then the site is asked straight, as browsers do it.
pub(super) fn find_routes(target: &Target, rules: &Rules) -> Vec<Route> {
    let find = rules.find_routes;
    let (tell, told) = mpsc::channel();
    let site = target.clone();
    let asked = spawn("home-guard-route", move || {
        let _nobody_waits = tell.send(find(&site));
    });
    let found = asked.map(|()| told.recv_timeout(rules.patience));
    found.ok().and_then(Result::ok).unwrap_or_else(|| {
        tracing::warn!("the system did not say in time whether a proxy is set; going straight");
        vec![Route::Direct]
    })
}

/// An HTTP proxy, which every connection is asked of with `CONNECT`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Proxy {
    host: String,
    port: u16,
}

impl Proxy {
    /// Reads `http://host:port`, as the system names it. Others are not spoken here.
    pub fn read(address: &str) -> Option<Self> {
        let url = Url::parse(address).ok()?;
        let is_known = matches!(url.scheme(), "http" | "https");
        let host = url.host_str().filter(|_| is_known)?;
        let host = host.trim_start_matches('[').trim_end_matches(']');
        Some(Self {
            host: host.to_owned(),
            port: url.port_or_known_default()?,
        })
    }

    pub(super) fn connect(&self, target: &Target) -> io::Result<TcpStream> {
        let found = (self.host.as_str(), self.port).to_socket_addrs()?;
        let mut last = io::Error::new(io::ErrorKind::NotFound, "the proxy has no address");
        for address in found {
            let stream = TcpStream::connect_timeout(&address, PATIENCE).and_then(|mut stream| {
                stream.set_read_timeout(Some(PATIENCE))?;
                ask(&mut stream, target)?;
                stream.set_read_timeout(None)?;
                Ok(stream)
            });
            match stream {
                Ok(stream) => return Ok(stream),
                Err(error) => last = error,
            }
        }
        Err(last)
    }
}

fn ask(proxy: &mut (impl Read + Write), target: &Target) -> io::Result<()> {
    let host = if target.host.contains(':') {
        format!("[{}]", target.host)
    } else {
        target.host.clone()
    };
    let site = format!("{host}:{}", target.port);
    proxy.write_all(format!("CONNECT {site} HTTP/1.1\r\nHost: {site}\r\n\r\n").as_bytes())?;
    let answer = read_head(proxy)?;
    let status = answer.split_whitespace().nth(1).unwrap_or_default();
    if status.len() == 3 && status.starts_with('2') {
        return Ok(());
    }
    let text = format!("the viewer's proxy answered {status:?}");
    Err(io::Error::new(io::ErrorKind::ConnectionRefused, text))
}

/// Reads to the empty line and not a byte further: what follows is the site's.
fn read_head(proxy: &mut impl Read) -> io::Result<String> {
    let mut head = Vec::new();
    while !head.ends_with(b"\r\n\r\n") {
        let mut byte = [0];
        proxy.read_exact(&mut byte)?;
        head.extend(byte);
        if head.len() > MOST_ANSWER {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "a proxy's answer has no end",
            ));
        }
    }
    Ok(String::from_utf8_lossy(&head).into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_proxy_is_read_as_the_system_names_it() {
        let read = |text| Proxy::read(text).map(|proxy| (proxy.host, proxy.port));
        assert_eq!(
            read("http://127.0.0.1:7890/"),
            Some(("127.0.0.1".into(), 7890))
        );
        assert_eq!(read("http://proxy.test"), Some(("proxy.test".into(), 80)));
        assert_eq!(read("http://[::1]:3128"), Some(("::1".into(), 3128)));
        assert_eq!(read("socks://127.0.0.1:1080"), None);
        assert_eq!(read("direct://"), None);
    }

    #[test]
    fn an_answer_is_read_to_its_end_only() {
        let mut answer = io::Cursor::new(b"HTTP/1.1 200 OK\r\nVia: x\r\n\r\nof the site".to_vec());
        assert!(read_head(&mut answer).expect("a head").contains(" 200 "));
        let mut rest = String::new();
        answer.read_to_string(&mut rest).expect("the rest");
        assert_eq!(rest, "of the site");
        let endless = vec![b'x'; MOST_ANSWER * 2];
        assert!(read_head(&mut io::Cursor::new(endless)).is_err());
    }
}
