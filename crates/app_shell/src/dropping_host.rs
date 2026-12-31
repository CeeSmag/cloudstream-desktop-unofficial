//! Test support: a web server on this PC that serves the files of a folder and can lose its
//! connection for a while.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

/// About 10 Mbit/s: a host on this PC would otherwise have sent the film before its line drops.
const CHUNK_BYTES: usize = 64 * 1024;
const CHUNK_PAUSE: Duration = Duration::from_millis(50);

#[derive(Default)]
struct Line {
    is_down: AtomicBool,
    next: AtomicUsize,
    /// A file that is never answered, although everything else is.
    bad: Mutex<Option<Bad>>,
    /// What is being served, to cut it off.
    open: Mutex<HashMap<usize, TcpStream>>,
}

/// How one file of a host that works fails, every time.
#[derive(Clone, Debug)]
pub(crate) enum Bad {
    /// The connection is closed without an answer.
    Reset(&'static str),
    /// Nothing comes, and the connection stays open.
    Silent(&'static str),
    /// The answer breaks off after this many bytes of the file.
    BreaksOff(&'static str, usize),
}

pub(crate) struct DroppingHost {
    port: u16,
    line: Arc<Line>,
}

impl DroppingHost {
    pub(crate) fn serving(folder: PathBuf) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("binds");
        let port = listener.local_addr().expect("an address").port();
        let line = Arc::new(Line::default());
        let (folder, for_clients) = (Arc::new(folder), Arc::clone(&line));
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let (folder, line) = (Arc::clone(&folder), Arc::clone(&for_clients));
                std::thread::spawn(move || serve(stream, &folder, &line));
            }
        });
        Self { port, line }
    }

    pub(crate) fn url(&self, path: &str) -> String {
        format!("http://127.0.0.1:{}/{path}", self.port)
    }

    pub(crate) fn never_gives(&self, bad: Bad) {
        *self.line.bad.lock().unwrap_or_else(PoisonError::into_inner) = Some(bad);
    }

    /// The connection is gone: what is being sent breaks off and every request fails at once.
    pub(crate) fn drop_line(&self) {
        self.line.is_down.store(true, Ordering::SeqCst);
        let mut open = self
            .line
            .open
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        for (_, stream) in open.drain() {
            let _ = stream.shutdown(Shutdown::Both);
        }
    }

    pub(crate) fn come_back(&self) {
        self.line.is_down.store(false, Ordering::SeqCst);
    }
}

fn serve(mut stream: TcpStream, folder: &Path, line: &Line) {
    let id = line.next.fetch_add(1, Ordering::SeqCst);
    if let Ok(copy) = stream.try_clone() {
        let mut open = line.open.lock().unwrap_or_else(PoisonError::into_inner);
        open.insert(id, copy);
    }
    if !line.is_down.load(Ordering::SeqCst) {
        // Copied: a lock that is held on would keep everybody waiting while one is.
        let bad = line
            .bad
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        let _ = answer(&mut stream, folder, bad.as_ref());
    }
    let mut open = line.open.lock().unwrap_or_else(PoisonError::into_inner);
    open.remove(&id);
}

/// Answers one request, ranges included.
fn answer(stream: &mut TcpStream, folder: &Path, bad: Option<&Bad>) -> std::io::Result<()> {
    let head = read_head(stream)?;
    let path = head.split(' ').nth(1).unwrap_or_default();
    let mut ends_at = usize::MAX;
    match bad {
        Some(Bad::Reset(name)) if path.ends_with(name) => return Ok(()),
        Some(Bad::Silent(name)) if path.ends_with(name) => {
            std::thread::sleep(Duration::from_secs(90));
            return Ok(());
        }
        Some(Bad::BreaksOff(name, at)) if path.ends_with(name) => ends_at = *at,
        _ => {}
    }
    let Ok(file) = std::fs::read(folder.join(path.trim_start_matches('/'))) else {
        return stream.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n");
    };
    let first = head
        .lines()
        .find_map(|line| line.strip_prefix("range: bytes="))
        .and_then(|range| range.split('-').next()?.parse::<usize>().ok());
    let from = first.unwrap_or(0).min(file.len());
    let status = match first {
        Some(_) => format!(
            "206 Partial Content\r\nContent-Range: bytes {from}-{}/{}",
            file.len().saturating_sub(1),
            file.len()
        ),
        None => "200 OK".to_owned(),
    };
    let body = &file[from..];
    write!(
        stream,
        "HTTP/1.1 {status}\r\nAccept-Ranges: bytes\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    )?;
    let sent = body.get(..ends_at.saturating_sub(from)).unwrap_or(body);
    for chunk in sent.chunks(CHUNK_BYTES) {
        stream.write_all(chunk)?;
        std::thread::sleep(CHUNK_PAUSE);
    }
    Ok(())
}

fn read_head(stream: &mut TcpStream) -> std::io::Result<String> {
    let mut head = Vec::new();
    let mut chunk = [0u8; 1024];
    while !head.windows(4).any(|window| window == b"\r\n\r\n") {
        match stream.read(&mut chunk)? {
            0 => break,
            count => head.extend_from_slice(&chunk[..count]),
        }
    }
    Ok(String::from_utf8_lossy(&head).to_ascii_lowercase())
}
