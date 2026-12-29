//! A web server on this PC that hands out one file with ranges, as a video host does.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};

/// Serves the file at `path` until the test ends; returns its address.
pub(crate) fn serve(path: &Path) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").expect("binds");
    let port = listener.local_addr().expect("an address").port();
    let path = path.to_path_buf();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let path = path.clone();
            // The player hangs up when it jumps; that is no error.
            std::thread::spawn(move || drop(answer(stream, &path)));
        }
    });
    format!("http://127.0.0.1:{port}/film")
}

fn answer(mut stream: TcpStream, path: &PathBuf) -> std::io::Result<()> {
    let mut head = Vec::new();
    let mut byte = [0_u8; 1];
    while !head.ends_with(b"\r\n\r\n") {
        stream.read_exact(&mut byte)?;
        head.extend(byte);
    }
    let text = String::from_utf8_lossy(&head).to_ascii_lowercase();
    let range = text.split("range: bytes=").nth(1);
    let from: u64 = range
        .and_then(|range| range.split('-').next()?.parse().ok())
        .unwrap_or(0);
    let mut file = File::open(path)?;
    let size = file.metadata()?.len();
    let status = if range.is_some() {
        "206 Partial Content"
    } else {
        "200 OK"
    };
    let head = format!(
        "HTTP/1.1 {status}\r\nContent-Type: application/octet-stream\r\nAccept-Ranges: bytes\r\n\
         Content-Range: bytes {from}-{}/{size}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        size.saturating_sub(1),
        size.saturating_sub(from)
    );
    stream.write_all(head.as_bytes())?;
    file.seek(SeekFrom::Start(from))?;
    std::io::copy(&mut file, &mut stream)?;
    Ok(())
}
