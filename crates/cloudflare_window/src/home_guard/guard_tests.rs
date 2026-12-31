//! The guard with real sockets on this computer. `x.localhost` and the like lead home; a site on the
//! internet is played by a name with an address of this computer and `allow_home`, or by the
//! viewer's proxy, which gets the sites' names and answers in their place.

use std::io::{Read, Write};
use std::net::{Shutdown, SocketAddr};
use std::sync::mpsc;
use std::thread::JoinHandle;

use super::*;

const LONG: Duration = Duration::from_secs(20);
const SHORT: Duration = Duration::from_millis(600);

fn straight(_: &Target) -> Vec<Route> {
    vec![Route::Direct]
}

fn rules(allow_home: bool) -> Rules {
    Rules {
        allow_home,
        names: Names::default(),
        find_routes: straight,
        patience: SHORT,
    }
}

/// A guard that answers on the returned port, without the folder's fixed one.
fn guard(rules: Rules) -> (u16, Arc<Door>) {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).expect("a port");
    let port = listener.local_addr().expect("an address").port();
    let door = Arc::new(Door {
        rules,
        refused: Refused::default(),
        open: AtomicUsize::new(0),
    });
    let its_door = Arc::clone(&door);
    std::thread::spawn(move || serve(&listener, &its_door));
    (port, door)
}

/// A server that says back what it hears, and whether anybody ever came.
fn echo() -> (u16, Arc<AtomicUsize>) {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).expect("a port");
    let port = listener.local_addr().expect("an address").port();
    let visits = Arc::new(AtomicUsize::new(0));
    let seen = Arc::clone(&visits);
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            seen.fetch_add(1, Ordering::SeqCst);
            std::thread::spawn(move || {
                let (mut from, mut to) = (stream.try_clone().expect("a copy"), stream);
                let _ended = io::copy(&mut from, &mut to);
                let _closed = to.shutdown(Shutdown::Write);
            });
        }
    });
    (port, visits)
}

/// Asks the guard for a way to `host`; what it said, and the connection.
fn ask(guard: u16, host: &str, port: u16) -> (u8, TcpStream) {
    let mut stream = TcpStream::connect((Ipv4Addr::LOCALHOST, guard)).expect("the guard");
    stream.set_read_timeout(Some(LONG)).expect("a limit");
    let mut says = vec![
        5,
        1,
        0,
        5,
        1,
        0,
        3,
        u8::try_from(host.len()).expect("short"),
    ];
    says.extend(host.as_bytes());
    says.extend(port.to_be_bytes());
    stream.write_all(&says).expect("asked");
    let mut hears = [0; 12];
    stream.read_exact(&mut hears).expect("answered");
    (hears[3], stream)
}

fn until(what: &str, is_so: impl Fn() -> bool) {
    let end = Instant::now() + LONG;
    while !is_so() {
        assert!(Instant::now() < end, "{what}");
        std::thread::sleep(Duration::from_millis(2));
    }
}

fn join(workers: Vec<JoinHandle<()>>) {
    let (done, is_done) = mpsc::channel();
    let count = workers.len();
    for worker in workers {
        let done = done.clone();
        std::thread::spawn(move || done.send(worker.join().is_ok()));
    }
    for _ in 0..count {
        assert!(is_done.recv_timeout(LONG).expect("no thread hangs"));
    }
}

#[test]
fn nothing_of_the_viewers_network_is_ever_asked() {
    let (site, visits) = echo();
    let (port, door) = guard(rules(false));
    for host in ["127.0.0.1", "localhost", "x.localhost", "0.0.0.0", "[::1]"] {
        assert_eq!(ask(port, host, site).0, 2, "{host}");
    }
    assert_eq!(visits.load(Ordering::SeqCst), 0);
    assert!(door.refused.contains("X.localhost"));
    assert!(!door.refused.contains("site.test"));
}

#[test]
fn a_site_is_reached_and_heard_to_its_end() {
    let (site, visits) = echo();
    let (port, door) = guard(rules(true));
    let (said, mut stream) = ask(port, "127.0.0.1", site);
    assert_eq!(said, 0);
    let all = vec![7; 300_000];
    let mut writer = stream.try_clone().expect("a copy");
    let sent = all.clone();
    let writing = std::thread::spawn(move || writer.write_all(&sent).expect("sent"));
    let mut back = vec![0; all.len()];
    stream.read_exact(&mut back).expect("heard");
    writing.join().expect("written");
    assert_eq!(back, all);
    assert_eq!(visits.load(Ordering::SeqCst), 1);
    drop(stream);
    until("the place is free again", || {
        door.open.load(Ordering::SeqCst) == 0
    });
}

/// The viewer's proxy: takes `CONNECT`, tells which site was asked for, and answers `status`.
fn viewers_proxy(status: &'static str) -> (SocketAddr, mpsc::Receiver<String>) {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).expect("a port");
    let address = listener.local_addr().expect("an address");
    let (tell, told) = mpsc::channel();
    std::thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            let mut head = Vec::new();
            while !head.ends_with(b"\r\n\r\n") {
                let mut byte = [0];
                stream.read_exact(&mut byte).expect("a request");
                head.extend(byte);
            }
            let head = String::from_utf8(head).expect("text");
            let _heard = tell.send(head.lines().next().unwrap_or_default().to_owned());
            let _said = stream.write_all(format!("HTTP/1.1 {status}\r\n\r\nhello").as_bytes());
        }
    });
    (address, told)
}

#[test]
fn the_viewers_own_proxy_stays_in_use_but_not_for_home() {
    static PROXY: Mutex<Option<SocketAddr>> = Mutex::new(None);
    fn through(_: &Target) -> Vec<Route> {
        let address = PROXY.lock().expect("a lock").expect("set");
        let proxy = Proxy::read(&format!("http://{address}")).expect("a proxy");
        vec![Route::Through(proxy)]
    }
    let (address, told) = viewers_proxy("200 Connection established");
    *PROXY.lock().expect("a lock") = Some(address);
    let (port, _) = guard(Rules {
        allow_home: false,
        names: Names::from_switches("--host-resolver-rules=\"MAP turned.test 127.0.0.1\""),
        find_routes: through,
        patience: SHORT,
    });
    // `.test` is nobody's name here; the viewer's proxy may know it all the same.
    let (said, mut stream) = ask(port, "site.test", 443);
    assert_eq!(said, 0);
    assert_eq!(
        told.recv_timeout(LONG).expect("asked"),
        "CONNECT site.test:443 HTTP/1.1"
    );
    let mut hello = [0; 5];
    stream.read_exact(&mut hello).expect("the site speaks");
    assert_eq!(&hello, b"hello");
    // What leads home as far as this computer knows is not asked of the proxy either.
    for host in ["x.localhost", "192.168.1.1", "turned.test"] {
        assert_eq!(ask(port, host, 80).0, 2, "{host}");
    }
    assert!(told.try_recv().is_err(), "the proxy is not asked for home");
}

#[test]
fn a_proxy_that_refuses_is_followed_by_the_next_way() {
    static PROXY: Mutex<Option<SocketAddr>> = Mutex::new(None);
    fn both(_: &Target) -> Vec<Route> {
        let address = PROXY.lock().expect("a lock").expect("set");
        let proxy = Proxy::read(&format!("http://{address}")).expect("a proxy");
        vec![Route::Through(proxy), Route::Direct]
    }
    let (address, told) = viewers_proxy("403 Forbidden");
    *PROXY.lock().expect("a lock") = Some(address);
    let (site, visits) = echo();
    let (port, _) = guard(Rules {
        allow_home: true,
        names: Names::default(),
        find_routes: both,
        patience: SHORT,
    });
    assert_eq!(ask(port, "127.0.0.1", site).0, 0);
    assert!(told.recv_timeout(LONG).is_ok());
    // The system connects before the site's own thread takes the visitor in.
    until("the site is visited", || visits.load(Ordering::SeqCst) == 1);
}

#[test]
fn a_system_that_does_not_name_the_way_holds_up_nobody_else() {
    fn hangs_for_one_site(target: &Target) -> Vec<Route> {
        if target.host == "slow.test" {
            std::thread::sleep(LONG);
        }
        vec![Route::Direct]
    }
    let (site, _) = echo();
    let names = "--host-resolver-rules=\"MAP slow.test 127.0.0.1,MAP quick.test 127.0.0.1\"";
    let (port, _) = guard(Rules {
        allow_home: true,
        names: Names::from_switches(names),
        find_routes: hangs_for_one_site,
        patience: SHORT,
    });
    let begun = Instant::now();
    let slow = std::thread::spawn(move || (ask(port, "slow.test", site).0, begun.elapsed()));
    for _ in 0..20 {
        assert_eq!(ask(port, "quick.test", site).0, 0);
    }
    assert!(
        begun.elapsed() < Duration::from_secs(4),
        "the others waited"
    );
    let (said, took) = slow.join().expect("an answer");
    assert_eq!(
        said, 0,
        "after the wait the judged address is asked straight"
    );
    assert!(took >= SHORT && took < LONG, "{took:?}");
}

#[test]
fn many_connections_at_once_keep_apart_and_leave_nothing_behind() {
    let (site, _) = echo();
    let (port, door) = guard(rules(true));
    let workers = (0..8_u8).map(|worker| {
        std::thread::spawn(move || {
            for round in 0..20_u8 {
                let (said, mut stream) = ask(port, "127.0.0.1", site);
                assert_eq!(said, 0);
                let mine = [worker, round, worker ^ round, 1];
                stream.write_all(&mine).expect("sent");
                if round % 3 == 0 {
                    continue; // gone without a word, as a closed page is
                }
                let mut back = [0; 4];
                stream.read_exact(&mut back).expect("heard");
                assert_eq!(back, mine);
            }
        })
    });
    join(workers.collect());
    until("every place is free again", || {
        door.open.load(Ordering::SeqCst) == 0
    });
}

#[test]
fn a_full_guard_takes_nobody_and_recovers() {
    let door = Arc::new(Door {
        rules: rules(true),
        refused: Refused::default(),
        open: AtomicUsize::new(0),
    });
    let most = Arc::new(AtomicUsize::new(0));
    let workers = (0..8).map(|_| {
        let (door, most) = (Arc::clone(&door), Arc::clone(&most));
        std::thread::spawn(move || {
            for _ in 0..200 {
                let seats: Vec<_> = (0..100).filter_map(|_| Seat::take(&door)).collect();
                most.fetch_max(seats.len(), Ordering::SeqCst);
                assert!(seats.len() <= MOST_CONNECTIONS);
            }
        })
    });
    join(workers.collect());
    assert_eq!(door.open.load(Ordering::SeqCst), 0);
    assert!(most.load(Ordering::SeqCst) > 0);
    let seats: Vec<_> = (0..MOST_CONNECTIONS).map(|_| Seat::take(&door)).collect();
    assert!(seats.iter().all(Option::is_some));
    assert!(Seat::take(&door).is_none());
    drop(seats);
    assert!(Seat::take(&door).is_some());
}

#[test]
fn refused_names_are_kept_from_many_threads_and_do_not_pile_up() {
    let refused = Refused::default();
    let workers = (0..8).map(|worker| {
        let refused = refused.clone();
        std::thread::spawn(move || {
            for round in 0..200 {
                let host = format!("h{}.localhost", (worker * 7 + round) % 90);
                refused.add(&host);
                let _known = refused.contains(&host);
            }
        })
    });
    join(workers.collect());
    refused.add("LAST.localhost");
    assert!(refused.contains("last.localhost"));
    assert_eq!(refused.0.lock().expect("a lock").len(), MOST_REFUSED);
}

#[test]
fn a_browser_folder_has_the_same_port_every_time() {
    let folder = Path::new("a-folder-of-this-test");
    let first = HomeGuard::start(folder, rules(false)).expect("a guard");
    // The first one keeps its port, so the second has to take another.
    let second = HomeGuard::start(folder, rules(false)).expect("a second guard");
    assert_ne!(first.port, second.port);
    let switches = first.browser_switches();
    assert!(switches.contains(&format!("socks5://127.0.0.1:{} ", first.port)));
}
