//! A connection that drops while a stream plays, against real sockets on the player's side.

use std::io::Cursor;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use super::*;
use crate::fake_origin::{get, request, Reply};
use crate::proxy_test_support::media_lines;
use crate::{Hop, HopResponse, UpstreamError};

const PIECES: usize = 40;
const PIECE: &[u8] = b"a piece of the video";
/// A request that was let go must be answered by then: far less than the pause it was in.
const AT_ONCE: Duration = Duration::from_millis(1_500);

/// A host on a connection that can be pulled out.
#[derive(Default)]
struct Line {
    is_down: AtomicBool,
    asked: AtomicUsize,
    failed: AtomicUsize,
    is_live: bool,
    /// The number of a piece that never comes, although the host answers everything else.
    bad_piece: Option<usize>,
}

impl Line {
    fn fails(&self, url: &str) -> bool {
        let is_bad = |n: usize| url.ends_with(&format!("/seg{n}.ts"));
        self.is_down.load(Ordering::SeqCst) || self.bad_piece.is_some_and(is_bad)
    }
}

impl Upstream for Line {
    fn get(&self, hop: &Hop) -> Result<HopResponse, UpstreamError> {
        self.asked.fetch_add(1, Ordering::SeqCst);
        if self.fails(&hop.url) {
            self.failed.fetch_add(1, Ordering::SeqCst);
            return Err(UpstreamError::Request {
                host: "cdn.test".to_owned(),
                reason: "no such host is known".to_owned(),
            });
        }
        let body = if hop.url.ends_with(".m3u8") {
            playlist(self.is_live).into_bytes()
        } else {
            PIECE.to_vec()
        };
        Ok(HopResponse {
            status: 200,
            headers: vec![("Content-Length".to_owned(), body.len().to_string())],
            body: Box::new(Cursor::new(body)),
        })
    }
}

fn playlist(is_live: bool) -> String {
    let pieces: String = (0..PIECES)
        .map(|n| format!("#EXTINF:4,\nseg{n}.ts\n"))
        .collect();
    let end = if is_live { "" } else { "#EXT-X-ENDLIST\n" };
    format!("#EXTM3U\n#EXT-X-TARGETDURATION:4\n{pieces}{end}")
}

/// A stream on `line`, open in a proxy.
struct Playing {
    proxy: Arc<StreamProxy>,
    line: Arc<Line>,
    pieces: Vec<String>,
}

fn open(line: Line, patience: Duration) -> Playing {
    let line = Arc::new(line);
    let config = ProxyConfig {
        patience,
        ..ProxyConfig::default()
    };
    let upstream = Arc::clone(&line) as Arc<dyn Upstream>;
    let proxy = Arc::new(StreamProxy::start_with(config, upstream).expect("starts"));
    let pieces = media_lines(&get(&proxy.open(&spec()).expect("opens")).text());
    assert_eq!(pieces.len(), PIECES);
    Playing {
        proxy,
        line,
        pieces,
    }
}

fn spec() -> StreamSpec {
    StreamSpec {
        url: "https://cdn.test/film.m3u8".to_owned(),
        ..StreamSpec::default()
    }
}

impl Playing {
    /// The first piece has played, then the connection goes.
    fn drop_after_the_first_piece(self) -> Self {
        assert_eq!(get(&self.pieces[0]).body, PIECE);
        self.line.is_down.store(true, Ordering::SeqCst);
        self
    }

    /// Asks for piece `n` as the player does, on another thread.
    fn ask(&self, n: usize) -> JoinHandle<std::io::Result<Reply>> {
        let piece = self.pieces[n].clone();
        std::thread::spawn(move || request("GET", &piece, &[]))
    }

    /// Returns once a request has failed `count` times, so that it waits (or is about to).
    fn wait_for_failures(&self, count: usize) {
        let deadline = Instant::now() + Duration::from_secs(10);
        while self.line.failed.load(Ordering::SeqCst) < count {
            assert!(Instant::now() < deadline, "nobody asked");
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

const LONG: Duration = Duration::from_secs(60);

#[test]
fn a_piece_asked_for_during_a_drop_comes_whole_once_the_connection_is_back() {
    let playing = open(Line::default(), LONG).drop_after_the_first_piece();
    let asked = playing.ask(1);
    playing.wait_for_failures(3);
    playing.line.is_down.store(false, Ordering::SeqCst);
    let reply = asked.join().expect("finished").expect("answered");
    assert_eq!((reply.status, reply.body.as_slice()), (200, PIECE));
}

#[test]
fn a_dead_host_while_the_stream_is_opened_fails_as_fast_as_ever() {
    let line = Line::default();
    line.is_down.store(true, Ordering::SeqCst);
    let upstream = Arc::new(line);
    let proxy = StreamProxy::start_with(ProxyConfig::default(), upstream.clone()).expect("starts");
    let started = Instant::now();
    assert_eq!(get(&proxy.open(&spec()).expect("opens")).status, 502);
    assert!(started.elapsed() < AT_ONCE);
    assert_eq!(upstream.asked.load(Ordering::SeqCst), 2);
}

#[test]
fn a_recorded_stream_that_was_given_up_is_refused_until_it_is_opened_again() {
    let playing = open(Line::default(), Duration::from_millis(300)).drop_after_the_first_piece();
    assert_eq!(get(&playing.pieces[1]).status, 502);
    playing.line.is_down.store(false, Ordering::SeqCst);
    let asked = playing.line.asked.load(Ordering::SeqCst);
    for piece in &playing.pieces {
        assert_eq!(
            get(piece).status,
            502,
            "the player must not skip into a hole"
        );
    }
    assert_eq!(playing.line.asked.load(Ordering::SeqCst), asked);
    let again = media_lines(&get(&playing.proxy.open(&spec()).expect("opens")).text());
    assert_eq!(get(&again[1]).body, PIECE, "opened again, it plays");
}

#[test]
fn a_live_stream_goes_on_by_itself_after_a_long_drop() {
    let line = Line {
        is_live: true,
        ..Line::default()
    };
    let playing = open(line, Duration::from_millis(300)).drop_after_the_first_piece();
    assert_eq!(get(&playing.pieces[1]).status, 502);
    playing.line.is_down.store(false, Ordering::SeqCst);
    assert_eq!(get(&playing.pieces[2]).body, PIECE);
}

/// What happens to the stream while the player's requests wait for its connection.
type Ending = fn(&StreamProxy);

/// Without `Patience::end` in the registry the requests wait their pause out, and `shutdown`
/// leaves them behind.
#[test]
fn requests_that_wait_stop_at_once_when_the_stream_is_closed_replaced_or_shut_down() {
    let endings: [(&str, Ending); 3] = [
        ("closed", StreamProxy::close),
        ("replaced", |proxy| {
            proxy.open(&spec()).expect("opens");
        }),
        ("shut down", StreamProxy::shutdown),
    ];
    let ends_every_wait = |how: &str, end: Ending| {
        let playing = open(Line::default(), LONG).drop_after_the_first_piece();
        let waiting: Vec<_> = (1..9).map(|n| playing.ask(n)).collect();
        // The fourth try of each comes after a pause of a second, the next after two.
        playing.wait_for_failures(8 * 4);
        let ended = Instant::now();
        end(&playing.proxy);
        for asked in waiting {
            let reply = asked.join().expect("finished");
            assert!(reply.is_err() || reply.is_ok_and(|reply| reply.status >= 400));
        }
        assert!(ended.elapsed() < AT_ONCE, "{how}: {:?}", ended.elapsed());
        if how == "shut down" {
            assert_eq!(playing.proxy.open_connections(), 0);
        }
    };
    std::thread::scope(|scope| {
        for (how, end) in endings {
            scope.spawn(move || ends_every_wait(how, end));
        }
    });
}

/// The connection comes back just as the player gives up, over and over: whatever wins, once one
/// request was refused for good no later one gets a piece. A player that did would go on behind
/// a hole. Fails without the state that is kept in `Patience::has_given_up`.
#[test]
fn a_drop_that_ends_just_as_the_player_gives_up_never_leaves_a_hole() {
    for round in 0..60_u64 {
        let playing = open(Line::default(), Duration::from_millis(20)).drop_after_the_first_piece();
        let line = Arc::clone(&playing.line);
        let back = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_micros(19_000 + round * 150));
            line.is_down.store(false, Ordering::SeqCst);
        });
        // The player reads the pieces in their order.
        let statuses: Vec<u16> = playing.pieces[1..9]
            .iter()
            .map(|url| get(url).status)
            .collect();
        back.join().expect("finished");
        let first_refused = statuses.iter().position(|status| *status == 502);
        if let Some(first) = first_refused {
            assert!(
                statuses[first..].iter().all(|status| *status == 502),
                "a hole: {statuses:?}"
            );
        }
    }
}

fn with_a_bad_piece(patience: Duration) -> Playing {
    let line = Line {
        bad_piece: Some(5),
        ..Line::default()
    };
    let playing = open(line, patience);
    assert_eq!(get(&playing.pieces[0]).body, PIECE);
    playing
}

/// The host is there, so the connection is not lost: the player skips the one piece.
#[test]
fn a_piece_that_never_comes_from_a_host_that_works_costs_only_that_piece() {
    let playing = with_a_bad_piece(Duration::from_millis(1_500));
    let statuses: Vec<u16> = playing.pieces[1..12]
        .iter()
        .map(|url| get(url).status)
        .collect();
    let mut expected = vec![200; 11];
    expected[4] = 502;
    assert_eq!(statuses, expected);
}

/// The player asks a dozen times before it skips a piece: the host is spared, and the viewer does
/// not wait for each of them.
#[test]
fn a_piece_that_never_comes_is_not_looked_for_again_with_every_try_of_the_player() {
    let playing = with_a_bad_piece(Duration::from_millis(1_500));
    assert_eq!(get(&playing.pieces[5]).status, 502);
    let asked = playing.line.asked.load(Ordering::SeqCst);
    let started = Instant::now();
    for _ in 0..12 {
        assert_eq!(get(&playing.pieces[5]).status, 502);
    }
    assert_eq!(playing.line.asked.load(Ordering::SeqCst), asked);
    assert!(started.elapsed() < Duration::from_secs(1));
}

/// The connection goes while a piece is looked for that never comes: that is a drop like any
/// other, and the piece alone is skipped when it is over.
#[test]
fn a_drop_while_a_bad_piece_is_looked_for_is_waited_out() {
    // A bad piece gets a tenth of this, and the drop lasts longer than that.
    let playing = with_a_bad_piece(Duration::from_secs(5));
    let bad = playing.ask(5);
    playing.wait_for_failures(1);
    playing.line.is_down.store(true, Ordering::SeqCst);
    let next = playing.ask(6);
    std::thread::sleep(Duration::from_millis(600));
    assert!(!next.is_finished(), "the player was told of the drop");
    playing.line.is_down.store(false, Ordering::SeqCst);
    let next = next.join().expect("finished").expect("answered");
    assert_eq!((next.status, next.body.as_slice()), (200, PIECE));
    let bad = bad.join().expect("finished").expect("answered");
    assert_eq!(bad.status, 502);
    assert_eq!(get(&playing.pieces[7]).status, 200, "not given up");
}

/// Another reader (separate sound, a live playlist) gets its pieces all the while: the request for
/// the bad one comes to an end all the same.
#[test]
fn a_piece_that_never_comes_ends_although_the_host_answers_another_reader() {
    let playing = with_a_bad_piece(Duration::from_millis(1_500));
    let (is_over, others) = (Arc::new(AtomicBool::new(false)), playing.pieces.clone());
    let reader = std::thread::spawn({
        let is_over = Arc::clone(&is_over);
        move || {
            for url in others.iter().skip(6).cycle() {
                if is_over.load(Ordering::SeqCst) || get(url).status != 200 {
                    return is_over.load(Ordering::SeqCst);
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            true
        }
    });
    let asked = playing.ask(5);
    let deadline = Instant::now() + Duration::from_secs(8);
    while !asked.is_finished() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(5));
    }
    let has_ended = asked.is_finished();
    is_over.store(true, Ordering::SeqCst);
    let was_served = reader.join().expect("finished");
    playing.proxy.close();
    assert!(has_ended, "it is asked again without end");
    let reply = asked.join().expect("finished").expect("answered");
    assert_eq!(reply.status, 502);
    assert!(was_served, "the other reader was refused");
}
