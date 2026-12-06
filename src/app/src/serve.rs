//! A tiny website for a folder the voice command made: 127.0.0.1 only, files of that folder only,
//! GET only. It lives until Teko quits; asking again for the same folder reuses it.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

static SERVED: Mutex<Vec<(PathBuf, u16, Arc<AtomicBool>)>> = Mutex::new(Vec::new());

/// Serves `root` and returns its port, and true when this call started it (an Undo may stop it).
pub fn serve(root: &Path) -> std::io::Result<(u16, bool)> {
    let root = root.canonicalize()?;
    let mut served = SERVED.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((_, port, _)) = served.iter().find(|(r, _, _)| *r == root) {
        return Ok((*port, false));
    }
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let port = listener.local_addr()?.port();
    let stop = Arc::new(AtomicBool::new(false));
    served.push((root.clone(), port, stop.clone()));
    std::thread::spawn(move || {
        // shortcut: one request at a time, enough for a small page and its files.
        for stream in listener.incoming().flatten() {
            if stop.load(Ordering::Acquire) {
                break;
            }
            let _ = answer(stream, &root, port);
        }
    });
    Ok((port, true))
}

/// Stops the website for `root` (Undo of a voice command). The port closes at once.
pub fn stop(root: &Path) {
    let root = root.canonicalize().unwrap_or_else(|_| root.to_path_buf());
    let mut served = SERVED.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(i) = served.iter().position(|(r, _, _)| *r == root) {
        let (_, port, flag) = served.remove(i);
        flag.store(true, Ordering::Release);
        // Wake the blocking accept so the thread sees the flag and drops the listener.
        let _ =
            TcpStream::connect_timeout(&([127, 0, 0, 1], port).into(), Duration::from_millis(300));
    }
}

fn answer(mut s: TcpStream, root: &Path, port: u16) -> std::io::Result<()> {
    s.set_read_timeout(Some(Duration::from_secs(3)))?;
    let mut buf = [0u8; 8192];
    let mut n = 0;
    while n < buf.len() && !buf[..n].windows(4).any(|w| w == b"\r\n\r\n") {
        match s.read(&mut buf[n..])? {
            0 => break,
            k => n += k,
        }
    }
    let head = String::from_utf8_lossy(&buf[..n]);
    let mut first = head.lines().next().unwrap_or("").split(' ');
    let (method, target) = (first.next().unwrap_or(""), first.next().unwrap_or("/"));
    // A web page could point its own name at 127.0.0.1 (DNS rebinding) and read this folder:
    // only this PC's own names are answered.
    let host = head
        .lines()
        .skip(1)
        .find_map(|l| {
            l.split_once(':')
                .filter(|(k, _)| k.eq_ignore_ascii_case("host"))
                .map(|(_, v)| v.trim().to_ascii_lowercase())
        })
        .unwrap_or_default();
    let local = [format!("127.0.0.1:{port}"), format!("localhost:{port}")].contains(&host);
    let file = (method == "GET" && local)
        .then(|| resolve(root, target))
        .flatten()
        .and_then(|p| std::fs::read(&p).ok().map(|b| (p, b)));
    match file {
        Some((p, body)) => {
            let head = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: {}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n",
                mime(&p),
                body.len()
            );
            s.write_all(head.as_bytes())?;
            s.write_all(&body)
        }
        None => s.write_all(
            b"HTTP/1.1 404 Not Found\r\nContent-Length: 9\r\nConnection: close\r\n\r\nNot found",
        ),
    }
}

/// The file a request path means, only when it is inside `root` (which is canonical).
fn resolve(root: &Path, target: &str) -> Option<PathBuf> {
    let path = target.split(['?', '#']).next()?;
    let path = decode(path)?;
    let mut p = root.to_path_buf();
    for part in path.split(['/', '\\']).filter(|x| !x.is_empty()) {
        if part == ".." || part.contains(':') {
            return None;
        }
        p.push(part);
    }
    if p.is_dir() {
        p.push("index.html");
    }
    let p = p.canonicalize().ok()?;
    (p.starts_with(root) && p.is_file()).then_some(p)
}

fn decode(s: &str) -> Option<String> {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' {
            let hex = std::str::from_utf8(b.get(i + 1..i + 3)?).ok()?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

fn mime(p: &Path) -> &'static str {
    match p
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase()
        .as_str()
    {
        "html" | "htm" => "text/html; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "json" => "application/json",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "ico" => "image/x-icon",
        "webp" => "image/webp",
        "txt" | "md" => "text/plain; charset=utf-8",
        _ => "application/octet-stream",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn get(port: u16, path: &str) -> String {
        get_as(port, path, &format!("127.0.0.1:{port}"))
    }

    fn get_as(port: u16, path: &str, host: &str) -> String {
        let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
        write!(s, "GET {path} HTTP/1.1\r\nHost: {host}\r\n\r\n").unwrap();
        let mut out = String::new();
        s.read_to_string(&mut out).unwrap();
        out
    }

    #[test]
    fn a_folder_is_served_on_localhost_and_nothing_outside_it() {
        let base = std::env::temp_dir().join(format!("teko-serve-{}", std::process::id()));
        let site = base.join("site");
        std::fs::create_dir_all(site.join("css")).unwrap();
        std::fs::write(site.join("index.html"), "<h1>calc</h1>").unwrap();
        std::fs::write(site.join("css").join("a b.css"), "body{}").unwrap();
        std::fs::write(base.join("secret.txt"), "no").unwrap();
        let (port, new) = serve(&site).unwrap();
        assert!(new);
        assert_eq!(
            serve(&site).unwrap(),
            (port, false),
            "same folder, same site"
        );
        let home = get(port, "/");
        assert!(
            home.starts_with("HTTP/1.1 200")
                && home.contains("text/html")
                && home.ends_with("<h1>calc</h1>")
        );
        assert!(get(port, "/css/a%20b.css?v=1").contains("text/css"));
        assert!(get_as(port, "/", &format!("LOCALHOST:{port}")).starts_with("HTTP/1.1 200"));
        for host in [
            "evil.example".to_string(),
            "evil.example:80".to_string(),
            format!("evil.example:{port}"),
            String::new(),
        ] {
            assert!(
                get_as(port, "/", &host).starts_with("HTTP/1.1 404"),
                "host {host}"
            );
        }
        for bad in [
            "/../secret.txt",
            "/%2e%2e/secret.txt",
            "/..%5csecret.txt",
            "/nope.html",
            "/C:/Windows/win.ini",
        ] {
            assert!(get(port, bad).starts_with("HTTP/1.1 404"), "{bad}");
        }
        // Undo stops it: the port no longer answers, and serving again starts a new one.
        stop(&site);
        std::thread::sleep(Duration::from_millis(100));
        assert!(TcpStream::connect_timeout(
            &([127, 0, 0, 1], port).into(),
            Duration::from_millis(300)
        )
        .is_err());
        assert!(serve(&site).unwrap().1);
        stop(&site);
        std::fs::remove_dir_all(&base).unwrap();
    }
}
