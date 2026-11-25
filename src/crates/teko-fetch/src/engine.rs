//! The download itself: parallel range connections writing straight into one file.

use crate::plan::{Plan, Seg};
use crate::probe::{probe, Probe};
use crate::{Error, Options};
use reqwest::header::{ACCEPT_ENCODING, IF_RANGE, RANGE};
use reqwest::{Client, StatusCode};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, AtomicU64, AtomicU8, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::task::JoinSet;

/// Bytes the resume file goes back by: a reserved chunk may not have reached the disk when Teko is killed.
const REWIND: u64 = 1 << 20;
const RETRIES: u32 = 6;
const RUN: u8 = 0;
const PAUSE: u8 = 1;
const CANCEL: u8 = 2;

#[derive(Debug, PartialEq)]
pub enum Outcome {
    Done(PathBuf),
    Paused,
    Cancelled,
}

/// What the interface reads while a download runs.
#[derive(Default)]
pub struct Progress {
    pub total: AtomicU64,
    pub done: AtomicU64,
    pub conns: AtomicU32,
    pub name: Mutex<String>,
    pub note: Mutex<String>,
}

/// What the interface changes while a download runs.
#[derive(Default)]
pub struct Control {
    state: AtomicU8,
    limit_kbps: AtomicU64,
    gate: Mutex<Option<Instant>>,
}

impl Control {
    pub fn pause(&self) {
        self.state.store(PAUSE, Relaxed);
    }
    pub fn cancel(&self) {
        self.state.store(CANCEL, Relaxed);
    }
    /// 0 means no limit. Applies to all connections together.
    pub fn set_limit_kbps(&self, kbps: u64) {
        self.limit_kbps.store(kbps, Relaxed);
    }
    fn stopped(&self) -> bool {
        self.state.load(Relaxed) != RUN
    }
    /// Waits so that the total speed stays under the limit.
    async fn pace(&self, bytes: u64) {
        let kbps = self.limit_kbps.load(Relaxed);
        if kbps == 0 {
            return;
        }
        let wait_until = {
            let mut gate = self.gate.lock().unwrap();
            let now = Instant::now();
            let start = gate.map_or(now, |g| g.max(now));
            *gate = Some(start + Duration::from_micros(bytes * 1_000_000 / (kbps * 1024)));
            start
        };
        tokio::time::sleep_until(tokio::time::Instant::from_std(wait_until)).await;
    }
}

#[derive(Default)]
pub struct Shared {
    pub progress: Progress,
    pub control: Control,
}

impl Shared {
    fn note(&self, text: &str) {
        *self.progress.note.lock().unwrap() = text.to_string();
    }
}

#[derive(Serialize, Deserialize)]
struct State {
    url: String,
    size: u64,
    validator: Option<String>,
    segs: Vec<Seg>,
}

/// Downloads `url` into `dir`. Calling it again for the same link resumes a paused or broken download.
pub async fn download(
    client: &Client,
    url: &str,
    dir: &Path,
    opt: &Options,
    sh: &Arc<Shared>,
) -> Result<Outcome, Error> {
    sh.note("Asking the server");
    let pr = probe(client, url, &opt.fallback_name).await?;
    fs::create_dir_all(dir)?;
    let name = pick_name(dir, &pr, url);
    *sh.progress.name.lock().unwrap() = name.clone();
    let paths = Paths {
        part: dir.join(format!("{name}.part")),
        state: dir.join(format!("{name}.brook")),
        end: dir.join(&name),
    };
    sh.progress.total.store(pr.size.unwrap_or(0), Relaxed);
    sh.progress.done.store(0, Relaxed);
    let result = match (pr.size, pr.ranges) {
        (Some(size), true) => multi(client, url, &pr, size, &paths, opt, sh).await,
        _ => {
            sh.note("This server sends one stream only");
            single(client, &pr, &paths, opt, sh).await
        }
    };
    if matches!(result, Err(Error::Changed | Error::Hash | Error::Size)) {
        let _ = fs::remove_file(&paths.part);
        let _ = fs::remove_file(&paths.state);
    }
    result
}

struct Paths {
    part: PathBuf,
    state: PathBuf,
    end: PathBuf,
}

/// Reuses the name of a matching paused download, else the first free name ("a.zip", "a (2).zip", ...).
fn pick_name(dir: &Path, pr: &Probe, url: &str) -> String {
    let wanted = &pr.name;
    if let Some(s) = load_state(&dir.join(format!("{wanted}.brook"))) {
        if s.url == url {
            return wanted.clone();
        }
    }
    let (stem, ext) = match wanted.rfind('.') {
        Some(i) if i > 0 => (&wanted[..i], &wanted[i..]),
        _ => (wanted.as_str(), ""),
    };
    (1u32..)
        .map(|n| {
            if n == 1 {
                wanted.clone()
            } else {
                format!("{stem} ({n}){ext}")
            }
        })
        .find(|n| {
            !dir.join(n).exists()
                && !dir.join(format!("{n}.part")).exists()
                && !dir.join(format!("{n}.brook")).exists()
        })
        .unwrap()
}

fn load_state(path: &Path) -> Option<State> {
    serde_json::from_slice(&fs::read(path).ok()?).ok()
}

fn save_state(path: &Path, st: &State) {
    let tmp = path.with_extension("brook.tmp");
    if fs::write(&tmp, serde_json::to_vec(st).unwrap_or_default()).is_ok() {
        let _ = fs::rename(&tmp, path);
    }
}

#[cfg(windows)]
fn write_all_at(f: &File, mut buf: &[u8], mut at: u64) -> std::io::Result<()> {
    use std::os::windows::fs::FileExt;
    while !buf.is_empty() {
        let n = f.seek_write(buf, at)?;
        buf = &buf[n..];
        at += n as u64;
    }
    Ok(())
}

#[cfg(unix)]
fn write_all_at(f: &File, buf: &[u8], at: u64) -> std::io::Result<()> {
    std::os::unix::fs::FileExt::write_all_at(f, buf, at)
}

struct Ctx {
    client: Client,
    url: String,
    validator: Option<String>,
    file: File,
    plan: Mutex<Plan>,
    sh: Arc<Shared>,
    failure: Mutex<Option<Error>>,
    cap: AtomicU32,
}

enum PartErr {
    Stop,
    Throttled,
    /// Connection broke; true when it had delivered bytes first.
    Retry(bool),
    Fatal(Error),
}

async fn multi(
    client: &Client,
    url: &str,
    pr: &Probe,
    size: u64,
    p: &Paths,
    opt: &Options,
    sh: &Arc<Shared>,
) -> Result<Outcome, Error> {
    let validator = pr.validator().map(str::to_string);
    let resumed = load_state(&p.state)
        .filter(|s| s.url == url && s.size == size && s.validator == validator)
        .filter(|_| p.part.metadata().map(|m| m.len() == size).unwrap_or(false));
    let conns = opt.connections.clamp(1, crate::MAX_CONNECTIONS);
    let (file, plan) = match resumed {
        Some(s) => {
            sh.note("Resuming");
            (
                fs::OpenOptions::new().write(true).open(&p.part)?,
                Plan::from_remaining(&s.segs),
            )
        }
        None => {
            let free = fs4::available_space(p.part.parent().unwrap_or(Path::new(".")))?;
            if free < size {
                return Err(Error::Space(size, free));
            }
            let f = File::create(&p.part)?;
            f.set_len(size)?;
            (f, Plan::new(size, conns))
        }
    };
    sh.progress.done.store(size - plan.left(), Relaxed);
    sh.note("");
    let cx = Arc::new(Ctx {
        client: client.clone(),
        url: pr.url.clone(),
        validator: validator.clone(),
        file,
        plan: Mutex::new(plan),
        sh: sh.clone(),
        failure: Mutex::new(None),
        cap: AtomicU32::new(conns),
    });
    // `rewind` is 0 once every connection has stopped: all reserved chunks are on disk then.
    let checkpoint = |cx: &Ctx, rewind: u64| {
        let segs = cx.plan.lock().unwrap().remaining(rewind);
        save_state(
            &p.state,
            &State {
                url: url.to_string(),
                size,
                validator: validator.clone(),
                segs,
            },
        );
    };
    checkpoint(&cx, REWIND);
    let saver = {
        let (cx, state, url, validator) = (
            cx.clone(),
            p.state.clone(),
            url.to_string(),
            validator.clone(),
        );
        tokio::spawn(async move {
            loop {
                tokio::time::sleep(Duration::from_secs(1)).await;
                let segs = cx.plan.lock().unwrap().remaining(REWIND);
                save_state(
                    &state,
                    &State {
                        url: url.clone(),
                        size,
                        validator: validator.clone(),
                        segs,
                    },
                );
            }
        })
    };

    let mut idle_rounds = 0;
    loop {
        let before = cx.plan.lock().unwrap().left();
        let mut set = JoinSet::new();
        for _ in 0..cx.cap.load(Relaxed) {
            set.spawn(worker(cx.clone()));
        }
        while set.join_next().await.is_some() {}
        if cx.sh.control.stopped()
            || cx.failure.lock().unwrap().is_some()
            || cx.plan.lock().unwrap().is_done()
        {
            break;
        }
        // Every connection left (the server refused them): wait, then try again with fewer.
        idle_rounds = if cx.plan.lock().unwrap().left() < before {
            0
        } else {
            idle_rounds + 1
        };
        if idle_rounds >= 8 {
            *cx.failure.lock().unwrap() = Some(Error::Status(503));
            break;
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
    saver.abort();

    if let Some(e) = cx.failure.lock().unwrap().take() {
        if !matches!(e, Error::Changed) {
            checkpoint(&cx, 0);
        }
        return Err(e);
    }
    match cx.sh.control.state.load(Relaxed) {
        CANCEL => {
            let _ = fs::remove_file(&p.part);
            let _ = fs::remove_file(&p.state);
            Ok(Outcome::Cancelled)
        }
        PAUSE => {
            checkpoint(&cx, 0);
            Ok(Outcome::Paused)
        }
        _ => finish(&cx.file, size, p, opt, sh).await,
    }
}

async fn worker(cx: Arc<Ctx>) {
    cx.sh.progress.conns.fetch_add(1, Relaxed);
    loop {
        if cx.sh.control.stopped() || cx.failure.lock().unwrap().is_some() {
            break;
        }
        let Some(id) = cx.plan.lock().unwrap().claim() else {
            break;
        };
        match run_part(&cx, id).await {
            Ok(()) => {}
            Err(PartErr::Stop) => {
                cx.plan.lock().unwrap().release(id);
                break;
            }
            Err(PartErr::Throttled) => {
                cx.plan.lock().unwrap().release(id);
                // Learn the server limit: one connection fewer from now on.
                let _ = cx
                    .cap
                    .try_update(Relaxed, Relaxed, |c| Some(c.saturating_sub(1).max(1)));
                cx.sh.note("The server limits connections, using fewer");
                break;
            }
            Err(PartErr::Fatal(e)) => {
                cx.plan.lock().unwrap().release(id);
                cx.failure.lock().unwrap().get_or_insert(e);
                break;
            }
            Err(PartErr::Retry(_)) => unreachable!("run_part handles retries"),
        }
    }
    cx.sh.progress.conns.fetch_sub(1, Relaxed);
}

/// Downloads part `id` to its end, reconnecting from where it stopped when the connection breaks.
async fn run_part(cx: &Ctx, id: usize) -> Result<(), PartErr> {
    let mut tries = 0;
    loop {
        let (pos, end) = cx.plan.lock().unwrap().span(id);
        if pos >= end {
            return Ok(());
        }
        match stream_part(cx, id, pos, end).await {
            Ok(()) => return Ok(()),
            Err(PartErr::Retry(progressed)) => {
                tries = if progressed { 1 } else { tries + 1 };
                if tries > RETRIES {
                    return Err(PartErr::Fatal(Error::Http(
                        "connection keeps failing".into(),
                    )));
                }
                tokio::time::sleep(Duration::from_millis(250 << tries.min(5))).await;
                if cx.sh.control.stopped() {
                    return Err(PartErr::Stop);
                }
            }
            Err(e) => return Err(e),
        }
    }
}

async fn stream_part(cx: &Ctx, id: usize, pos: u64, end: u64) -> Result<(), PartErr> {
    let mut req = cx
        .client
        .get(&cx.url)
        .header(RANGE, format!("bytes={pos}-{}", end - 1))
        .header(ACCEPT_ENCODING, "identity");
    if let Some(v) = &cx.validator {
        req = req.header(IF_RANGE, v);
    }
    let mut resp = req.send().await.map_err(|_| PartErr::Retry(false))?;
    match resp.status() {
        StatusCode::PARTIAL_CONTENT => {}
        // The server ignored the range or the file changed: bytes would not fit together.
        StatusCode::OK | StatusCode::RANGE_NOT_SATISFIABLE => {
            return Err(PartErr::Fatal(Error::Changed))
        }
        StatusCode::TOO_MANY_REQUESTS | StatusCode::SERVICE_UNAVAILABLE => {
            return Err(PartErr::Throttled)
        }
        s if s.is_server_error() => return Err(PartErr::Retry(false)),
        s => return Err(PartErr::Fatal(Error::Status(s.as_u16()))),
    }
    let mut progressed = false;
    loop {
        if cx.sh.control.stopped() {
            return Err(PartErr::Stop);
        }
        let chunk = match resp.chunk().await {
            Ok(Some(c)) => c,
            Ok(None) => break,
            Err(_) => return Err(PartErr::Retry(progressed)),
        };
        let (at, len) = cx.plan.lock().unwrap().take(id, chunk.len() as u64);
        if len == 0 {
            return Ok(()); // another connection took the rest of this part
        }
        write_all_at(&cx.file, &chunk[..len as usize], at).map_err(|e| PartErr::Fatal(e.into()))?;
        cx.sh.progress.done.fetch_add(len, Relaxed);
        progressed = true;
        if len < chunk.len() as u64 {
            return Ok(());
        }
        cx.sh.control.pace(len).await;
    }
    let (pos, end) = cx.plan.lock().unwrap().span(id);
    if pos < end {
        return Err(PartErr::Retry(progressed));
    }
    Ok(())
}

/// One stream, no resume: the fallback when the server has no ranges or no size.
async fn single(
    client: &Client,
    pr: &Probe,
    p: &Paths,
    opt: &Options,
    sh: &Arc<Shared>,
) -> Result<Outcome, Error> {
    let mut resp = client
        .get(&pr.url)
        .header(ACCEPT_ENCODING, "identity")
        .send()
        .await?;
    if !resp.status().is_success() {
        return Err(Error::Status(resp.status().as_u16()));
    }
    let total = resp.content_length();
    if let Some(t) = total {
        let free = fs4::available_space(p.part.parent().unwrap_or(Path::new(".")))?;
        if free < t {
            return Err(Error::Space(t, free));
        }
        sh.progress.total.store(t, Relaxed);
    }
    let file = File::create(&p.part)?;
    sh.progress.conns.store(1, Relaxed);
    let mut at = 0u64;
    let result: Result<(), Error> = async {
        while let Some(chunk) = resp.chunk().await? {
            if sh.control.stopped() {
                return Ok(());
            }
            write_all_at(&file, &chunk, at)?;
            at += chunk.len() as u64;
            sh.progress.done.store(at, Relaxed);
            sh.control.pace(chunk.len() as u64).await;
        }
        Ok(())
    }
    .await;
    sh.progress.conns.store(0, Relaxed);
    if let Err(e) = result {
        let _ = fs::remove_file(&p.part);
        return Err(e);
    }
    if sh.control.stopped() {
        let _ = fs::remove_file(&p.part);
        return Ok(if sh.control.state.load(Relaxed) == CANCEL {
            Outcome::Cancelled
        } else {
            Outcome::Paused
        });
    }
    if total.is_some_and(|t| t != at) {
        let _ = fs::remove_file(&p.part);
        return Err(Error::Size);
    }
    finish(&file, at, p, opt, sh).await
}

async fn finish(
    file: &File,
    size: u64,
    p: &Paths,
    opt: &Options,
    sh: &Arc<Shared>,
) -> Result<Outcome, Error> {
    file.sync_all()?;
    if p.part.metadata()?.len() != size {
        return Err(Error::Size);
    }
    if let Some(want) = &opt.sha256 {
        sh.note("Checking the file");
        let path = p.part.clone();
        let got = tokio::task::spawn_blocking(move || sha256_file(&path))
            .await
            .map_err(|e| Error::Io(e.to_string()))??;
        if !got.eq_ignore_ascii_case(want.trim()) {
            return Err(Error::Hash);
        }
    }
    fs::rename(&p.part, &p.end)?;
    let _ = fs::remove_file(&p.state);
    sh.note("");
    Ok(Outcome::Done(p.end.clone()))
}

pub fn sha256_file(path: &Path) -> std::io::Result<String> {
    use std::io::Read;
    let mut f = File::open(path)?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(h.finalize().iter().map(|b| format!("{b:02x}")).collect())
}
