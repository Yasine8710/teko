use std::path::PathBuf;
use std::sync::atomic::Ordering::Relaxed;
use std::sync::Arc;
use std::time::{Duration, Instant};
use teko_fetch::testserver::{sample, start, Config, Server};
use teko_fetch::{client, download, sha256_file, Options, Outcome, Shared};

const MB: usize = 1024 * 1024;

fn dir(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("teko-fetch-test-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    d
}

fn hash(data: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(data)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

async fn run(srv: &Server, d: &std::path::Path, conns: u32) -> (Outcome, Duration) {
    let sh = Arc::new(Shared::default());
    let t = Instant::now();
    let opt = Options {
        connections: conns,
        sha256: Some(hash(&srv.config.data)),
        ..Options::default()
    };
    let out = download(&client().unwrap(), &srv.url, d, &opt, &sh)
        .await
        .unwrap();
    (out, t.elapsed())
}

fn done(o: Outcome, data: &[u8]) {
    let Outcome::Done(p) = o else {
        panic!("not done: {o:?}")
    };
    assert_eq!(sha256_file(&p).unwrap(), hash(data));
}

#[tokio::test(flavor = "multi_thread")]
async fn full_download_is_byte_exact() {
    let srv = start(Config::new(sample(5 * MB + 17))).await;
    let d = dir("full");
    let (o, _) = run(&srv, &d, 8).await;
    done(o, &srv.config.data);
    assert!(srv.peak.load(Relaxed) > 1, "used several connections");
    let left: Vec<_> = std::fs::read_dir(&d)
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    assert_eq!(left.len(), 1, "no .part or .brook left: {left:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn throttled_server_is_much_faster_with_parts() {
    let mut c = Config::new(sample(4 * MB));
    c.per_conn_bps = Some(MB as u64); // 1 MB/s per connection
    let srv = start(c).await;
    let (o1, one) = run(&srv, &dir("slow1"), 1).await;
    done(o1, &srv.config.data);
    let (o8, eight) = run(&srv, &dir("slow8"), 8).await;
    done(o8, &srv.config.data);
    println!("1 connection {one:?}, 8 connections {eight:?}");
    assert!(
        one.as_secs_f64() > eight.as_secs_f64() * 3.0,
        "gain too small: {one:?} vs {eight:?}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn server_connection_cap_is_learned() {
    let mut c = Config::new(sample(4 * MB));
    c.max_conns = Some(3);
    c.per_conn_bps = Some(4 * MB as u64);
    let srv = start(c).await;
    let (o, _) = run(&srv, &dir("cap"), 8).await;
    done(o, &srv.config.data);
}

#[tokio::test(flavor = "multi_thread")]
async fn dropped_connections_are_survived() {
    let mut c = Config::new(sample(4 * MB));
    c.drop_after = Some(300 * 1024);
    let srv = start(c).await;
    let (o, _) = run(&srv, &dir("drop"), 4).await;
    done(o, &srv.config.data);
}

#[tokio::test(flavor = "multi_thread")]
async fn no_range_support_falls_back_to_one_stream() {
    let mut c = Config::new(sample(3 * MB));
    c.ranges = false;
    let srv = start(c).await;
    let (o, _) = run(&srv, &dir("norange"), 8).await;
    done(o, &srv.config.data);
    assert_eq!(
        srv.peak.load(Relaxed),
        1,
        "one stream at a time, never parallel"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn pause_then_resume_does_not_start_over() {
    let mut c = Config::new(sample(6 * MB));
    c.per_conn_bps = Some(MB as u64);
    let srv = start(c).await;
    let d = dir("resume");
    let sh = Arc::new(Shared::default());
    let opt = Options {
        connections: 4,
        sha256: Some(hash(&srv.config.data)),
        ..Options::default()
    };
    let (cl, url, d2, sh2) = (client().unwrap(), srv.url.clone(), d.clone(), sh.clone());
    let opt2 = opt.clone();
    let first = tokio::spawn(async move { download(&cl, &url, &d2, &opt2, &sh2).await.unwrap() });
    tokio::time::sleep(Duration::from_millis(1200)).await;
    sh.control.pause();
    assert_eq!(first.await.unwrap(), Outcome::Paused);
    let got = sh.progress.done.load(Relaxed);
    assert!(got > 0 && got < 6 * MB as u64, "paused part way: {got}");

    let sh = Arc::new(Shared::default());
    let o = download(&client().unwrap(), &srv.url, &d, &opt, &sh)
        .await
        .unwrap();
    done(o, &srv.config.data);
    let sent = srv.sent.load(Relaxed) as f64;
    assert!(
        sent < 6.0 * MB as f64 * 1.3,
        "resume re-downloaded too much: {sent}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn changed_file_restarts_instead_of_mixing_versions() {
    let mut c = Config::new(sample(4 * MB));
    c.per_conn_bps = Some(MB as u64);
    let srv = start(c).await;
    let d = dir("changed");
    let sh = Arc::new(Shared::default());
    let opt = Options {
        connections: 4,
        ..Options::default()
    };
    let (cl, url, d2, sh2, o2) = (
        client().unwrap(),
        srv.url.clone(),
        d.clone(),
        sh.clone(),
        opt.clone(),
    );
    let first = tokio::spawn(async move { download(&cl, &url, &d2, &o2, &sh2).await.unwrap() });
    tokio::time::sleep(Duration::from_millis(800)).await;
    sh.control.pause();
    assert_eq!(first.await.unwrap(), Outcome::Paused);

    *srv.config.etag.lock().unwrap() = "\"v2\"".into();
    let sh = Arc::new(Shared::default());
    let opt = Options {
        sha256: Some(hash(&srv.config.data)),
        ..opt
    };
    let o = download(&client().unwrap(), &srv.url, &d, &opt, &sh)
        .await
        .unwrap();
    done(o, &srv.config.data);
}

#[tokio::test(flavor = "multi_thread")]
async fn wrong_hash_is_rejected_and_cleaned() {
    let srv = start(Config::new(sample(MB))).await;
    let d = dir("hash");
    let opt = Options {
        sha256: Some("00".repeat(32)),
        ..Options::default()
    };
    let r = download(
        &client().unwrap(),
        &srv.url,
        &d,
        &opt,
        &Arc::new(Shared::default()),
    )
    .await;
    assert!(matches!(r, Err(teko_fetch::Error::Hash)));
    assert_eq!(std::fs::read_dir(&d).unwrap().count(), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn existing_file_is_never_overwritten() {
    let srv = start(Config::new(sample(MB))).await;
    let d = dir("name");
    std::fs::create_dir_all(&d).unwrap();
    std::fs::write(d.join("test.bin"), b"mine").unwrap();
    let (o, _) = run(&srv, &d, 2).await;
    let Outcome::Done(p) = o else { panic!() };
    assert_eq!(p.file_name().unwrap(), "test (2).bin");
    assert_eq!(std::fs::read(d.join("test.bin")).unwrap(), b"mine");
}

#[tokio::test(flavor = "multi_thread")]
async fn speed_limit_holds() {
    let srv = start(Config::new(sample(2 * MB))).await;
    let sh = Arc::new(Shared::default());
    sh.control.set_limit_kbps(1024); // 1 MB/s for everything
    let t = Instant::now();
    let o = download(
        &client().unwrap(),
        &srv.url,
        &dir("limit"),
        &Options::default(),
        &sh,
    )
    .await
    .unwrap();
    done(o, &srv.config.data);
    assert!(
        t.elapsed().as_secs_f64() > 1.5,
        "2 MB at 1 MB/s took {:?}",
        t.elapsed()
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn cancel_removes_leftovers() {
    let mut c = Config::new(sample(6 * MB));
    c.per_conn_bps = Some(MB as u64);
    let srv = start(c).await;
    let d = dir("cancel");
    let sh = Arc::new(Shared::default());
    let (cl, url, d2, sh2) = (client().unwrap(), srv.url.clone(), d.clone(), sh.clone());
    let t = tokio::spawn(async move {
        download(&cl, &url, &d2, &Options::default(), &sh2)
            .await
            .unwrap()
    });
    tokio::time::sleep(Duration::from_millis(600)).await;
    sh.control.cancel();
    assert_eq!(t.await.unwrap(), Outcome::Cancelled);
    assert_eq!(std::fs::read_dir(&d).unwrap().count(), 0);
}
