//! `cargo run --release -p teko-fetch --example bench -- <url> [connections...]`
//! Downloads the link once per connection count into a temp folder and prints time, speed and hash.

use std::sync::atomic::Ordering::Relaxed;
use std::sync::Arc;
use std::time::{Duration, Instant};
use teko_fetch::{client, download, sha256_file, Options, Outcome, Shared};

#[tokio::main]
async fn main() {
    let mut args = std::env::args().skip(1);
    let url = args.next().expect("usage: bench <url> [connections...]");
    let mut counts: Vec<u32> = args.filter_map(|a| a.parse().ok()).collect();
    if counts.is_empty() {
        counts = vec![1, 8];
    }
    let client = client().unwrap();
    for n in counts {
        let dir = std::env::temp_dir().join(format!("brook-bench-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let sh = Arc::new(Shared::default());
        let watch = sh.clone();
        let ticker = tokio::spawn(async move {
            loop {
                tokio::time::sleep(Duration::from_secs(2)).await;
                let (d, t) = (
                    watch.progress.done.load(Relaxed),
                    watch.progress.total.load(Relaxed),
                );
                eprintln!(
                    "  {:.1}/{:.1} MB, {} connections",
                    d as f64 / 1e6,
                    t as f64 / 1e6,
                    watch.progress.conns.load(Relaxed)
                );
            }
        });
        let t = Instant::now();
        let opt = Options {
            connections: n,
            ..Options::default()
        };
        match download(&client, &url, &dir, &opt, &sh).await {
            Ok(Outcome::Done(p)) => {
                let secs = t.elapsed().as_secs_f64();
                let size = p.metadata().unwrap().len() as f64;
                println!(
                    "{n} connections: {secs:.1}s, {:.1} MB/s, {:.1} MB, sha256 {}",
                    size / 1e6 / secs,
                    size / 1e6,
                    sha256_file(&p).unwrap()
                );
            }
            other => println!("{n} connections: {other:?}"),
        }
        ticker.abort();
        let _ = std::fs::remove_dir_all(&dir);
    }
}
