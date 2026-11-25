//! Local HTTP file server for tests and benchmarks: it can throttle each connection, cap connections,
//! drop connections, hide range support and change the file under the client.

use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

#[derive(Clone)]
pub struct Config {
    pub data: Arc<Vec<u8>>,
    /// Bytes per second each connection may receive.
    pub per_conn_bps: Option<u64>,
    /// More simultaneous connections than this get a 503.
    pub max_conns: Option<usize>,
    /// Without this the server ignores `Range` and sends no `Accept-Ranges`.
    pub ranges: bool,
    /// Close each response after this many bytes.
    pub drop_after: Option<usize>,
    pub etag: Arc<Mutex<String>>,
    pub file_name: String,
}

impl Config {
    pub fn new(data: Vec<u8>) -> Config {
        Config {
            data: Arc::new(data),
            per_conn_bps: None,
            max_conns: None,
            ranges: true,
            drop_after: None,
            etag: Arc::new(Mutex::new("\"v1\"".into())),
            file_name: "test.bin".into(),
        }
    }
}

pub struct Server {
    pub url: String,
    pub config: Config,
    /// Highest number of simultaneous connections seen.
    pub peak: Arc<AtomicUsize>,
    /// Bytes sent in response bodies.
    pub sent: Arc<AtomicU64>,
}

/// Deterministic pseudo-random bytes, so a wrong byte order shows up in the hash.
pub fn sample(len: usize) -> Vec<u8> {
    let mut x = 0x9E37_79B9_7F4A_7C15u64;
    (0..len)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            (x >> 24) as u8
        })
        .collect()
}

pub async fn start(config: Config) -> Server {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!(
        "http://{}/{}",
        listener.local_addr().unwrap(),
        config.file_name
    );
    let (live, peak, sent) = (
        Arc::new(AtomicUsize::new(0)),
        Arc::new(AtomicUsize::new(0)),
        Arc::new(AtomicU64::new(0)),
    );
    let (cfg, p, s) = (config.clone(), peak.clone(), sent.clone());
    tokio::spawn(async move {
        loop {
            let Ok((sock, _)) = listener.accept().await else {
                return;
            };
            let (cfg, live, peak, sent) = (cfg.clone(), live.clone(), p.clone(), s.clone());
            tokio::spawn(async move {
                let now = live.fetch_add(1, Relaxed) + 1;
                peak.fetch_max(now, Relaxed);
                let busy = cfg.max_conns.is_some_and(|m| now > m);
                let _ = serve(sock, &cfg, busy, &sent).await;
                live.fetch_sub(1, Relaxed);
            });
        }
    });
    Server {
        url,
        config,
        peak,
        sent,
    }
}

async fn serve(
    mut sock: TcpStream,
    cfg: &Config,
    busy: bool,
    sent: &AtomicU64,
) -> std::io::Result<()> {
    let mut buf = Vec::new();
    let mut tmp = [0u8; 2048];
    while !buf.windows(4).any(|w| w == b"\r\n\r\n") {
        let n = sock.read(&mut tmp).await?;
        if n == 0 {
            return Ok(());
        }
        buf.extend_from_slice(&tmp[..n]);
    }
    let head = String::from_utf8_lossy(&buf).to_string();
    if busy {
        return sock.write_all(b"HTTP/1.1 503 Service Unavailable\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").await;
    }
    let header = |name: &str| {
        head.lines().find_map(|l| {
            let (k, v) = l.split_once(':')?;
            k.eq_ignore_ascii_case(name).then(|| v.trim().to_string())
        })
    };
    let total = cfg.data.len();
    let etag = cfg.etag.lock().unwrap().clone();
    let mut range = None;
    if cfg.ranges {
        let if_range_ok = header("if-range").is_none_or(|v| v == etag);
        if let (Some(r), true) = (header("range"), if_range_ok) {
            if let Some(spec) = r.strip_prefix("bytes=") {
                let (a, b) = spec.split_once('-').unwrap_or((spec, ""));
                let a: usize = a.parse().unwrap_or(0);
                let b: usize = b.parse().unwrap_or(total - 1);
                if a >= total {
                    return sock.write_all(b"HTTP/1.1 416 Range Not Satisfiable\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").await;
                }
                range = Some((a, b.min(total - 1)));
            }
        }
    }
    let (status, a, b) = match range {
        Some((a, b)) => ("206 Partial Content", a, b),
        None => ("200 OK", 0, total.saturating_sub(1)),
    };
    let mut out = format!(
        "HTTP/1.1 {status}\r\nContent-Length: {}\r\nETag: {etag}\r\nContent-Disposition: attachment; filename=\"{}\"\r\nConnection: close\r\n",
        b + 1 - a,
        cfg.file_name
    );
    if cfg.ranges {
        out += "Accept-Ranges: bytes\r\n";
    }
    if range.is_some() {
        out += &format!("Content-Range: bytes {a}-{b}/{total}\r\n");
    }
    out += "\r\n";
    sock.write_all(out.as_bytes()).await?;

    let body = &cfg.data[a..=b];
    let piece = 16 * 1024;
    let mut sent_here = 0;
    for chunk in body.chunks(piece) {
        if cfg.drop_after.is_some_and(|d| sent_here >= d) {
            return Ok(());
        }
        sock.write_all(chunk).await?;
        sent_here += chunk.len();
        sent.fetch_add(chunk.len() as u64, Relaxed);
        if let Some(bps) = cfg.per_conn_bps {
            tokio::time::sleep(Duration::from_micros(chunk.len() as u64 * 1_000_000 / bps)).await;
        }
    }
    sock.flush().await
}
