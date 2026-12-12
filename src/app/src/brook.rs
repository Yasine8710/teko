//! Brook: fast downloads in parts. A small badge (Pebble inside a progress ring) in a screen corner;
//! click it for a card with the downloads. The engine is `prism-engine` (MIT, see THIRD_PARTY.md).

use crate::{log, State};
use prism_engine::{
    Completed, DownloadHandle, DownloadRequest, DownloadState, Engine, EngineConfig, EngineError,
    ProgressSnapshot, ResumeState, Url,
};
use serde::Serialize;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};
use tauri::{
    AppHandle, Emitter, Manager, PhysicalPosition, PhysicalSize, WebviewUrl, WebviewWindow,
    WebviewWindowBuilder,
};
use teko_core::settings::Corner;
use teko_core::sfx::Sfx;
use teko_pebble::window::primary_work_area;

const LABEL: &str = "brook";
/// Margin from the screen edge, CSS pixels.
const MARGIN: f64 = 14.0;
/// How long the badge stays after the last download ended and the card is closed.
const LINGER: Duration = Duration::from_secs(12);
/// How often a running download writes its resume file, so a restart of Teko loses little.
const CHECKPOINT: Duration = Duration::from_secs(3);
/// Links to these kinds of file are offered when copied.
/// At most this many files are offered from one page.
const MAX_PAGE_FILES: usize = 20;
const FILE_EXTS: &[&str] = &[
    "zip", "7z", "rar", "tar", "gz", "xz", "iso", "img", "exe", "msi", "msix", "dmg", "pkg", "deb",
    "rpm", "apk", "bin", "mp4", "mkv", "avi", "mov", "webm", "mp3", "flac", "wav", "pdf", "epub",
    "whl", "jar",
];

#[derive(Clone, PartialEq)]
enum St {
    Run,
    Paused,
    Done,
    Failed(String),
    /// A copied link waiting for a yes.
    Offer,
    /// Put off until this time (Unix seconds), "Tonight" (#126).
    Queued(i64),
}

struct Job {
    id: u32,
    url: String,
    name: String,
    state: St,
    /// The engine job of the latest launch; `None` before the first one.
    handle: Option<DownloadHandle>,
    /// (total, done) saved when this launch resumed, shown until the engine has asked the server.
    before: (u64, u64),
    path: Option<PathBuf>,
    finished_at: Option<Instant>,
    /// The SHA-256 the site publishes for this file, when Brook found one (#126).
    sha256: Option<String>,
    /// The finished file matched it (Some(true)) or not (Some(false)).
    checked: Option<bool>,
}

static JOBS: Mutex<Vec<Job>> = Mutex::new(Vec::new());
static NEXT: AtomicU32 = AtomicU32::new(1);
static OPEN: AtomicBool = AtomicBool::new(false);
static TICKER: AtomicBool = AtomicBool::new(false);
/// The shortcut built the window and wants the card open once the page has loaded.
static WANT_OPEN: AtomicBool = AtomicBool::new(false);

fn jobs() -> std::sync::MutexGuard<'static, Vec<Job>> {
    JOBS.lock().unwrap_or_else(|e| e.into_inner())
}

#[derive(Serialize, Clone)]
pub struct JobView {
    id: u32,
    name: String,
    /// run, paused, done, failed or offer.
    state: &'static str,
    error: String,
    percent: f64,
    total: u64,
    done: u64,
    speed: f64,
    conns: u32,
    note: String,
    /// "ok" or "bad" once the file was checked against the site's SHA-256, else "".
    checked: &'static str,
    /// For a queued one: when it starts, Unix seconds (0 otherwise).
    starts: i64,
}

fn views() -> Vec<JobView> {
    jobs()
        .iter()
        .rev()
        .map(|j| {
            let snap = j.handle.as_ref().map(DownloadHandle::snapshot);
            // While probing, the engine knows the total but reports 0 bytes done.
            let (total, done) = match &snap {
                Some(s) if s.state != DownloadState::Probing => {
                    (s.total.unwrap_or(0), s.downloaded)
                }
                _ => j.before,
            };
            let (speed, conns, note) = snap.as_ref().map_or_else(
                || (0.0, 0, String::new()),
                |s| (s.speed as f64, s.active_connections, note(s)),
            );
            let (state, error) = match &j.state {
                St::Run => ("run", String::new()),
                St::Paused => ("paused", String::new()),
                St::Done => ("done", String::new()),
                St::Failed(e) => ("failed", e.clone()),
                St::Offer => ("offer", String::new()),
                St::Queued(_) => ("queued", String::new()),
            };
            JobView {
                id: j.id,
                name: snap
                    .and_then(|s| s.file_name)
                    .unwrap_or_else(|| j.name.clone()),
                state,
                error,
                percent: if j.state == St::Done {
                    100.0
                } else if total > 0 {
                    done as f64 * 100.0 / total as f64
                } else {
                    0.0
                },
                total,
                done,
                speed: if j.state == St::Run { speed } else { 0.0 },
                checked: match j.checked {
                    Some(true) => "ok",
                    Some(false) => "bad",
                    None => "",
                },
                starts: match j.state {
                    St::Queued(t) => t,
                    _ => 0,
                },
                conns,
                note,
            }
        })
        .collect()
}

/// The line under the name while a download runs (the same words as the old engine).
fn note(s: &ProgressSnapshot) -> String {
    match s.state {
        DownloadState::Probing => teko_core::i18n::t("eng.brook.asking"),
        DownloadState::Finalizing => teko_core::i18n::t("eng.brook.checking"),
        // The engine keeps retrying a server that stopped answering; say so instead of a silent 0 B/s.
        DownloadState::Downloading if s.active_connections == 0 && s.speed == 0 => {
            teko_core::i18n::t("eng.brook.waiting")
        }
        DownloadState::Downloading if !s.resumable => teko_core::i18n::t("eng.brook.one_stream"),
        _ => String::new(),
    }
}

fn engine() -> &'static Engine {
    static ENGINE: OnceLock<Engine> = OnceLock::new();
    ENGINE.get_or_init(|| {
        Engine::new(EngineConfig {
            user_agent: "Teko-Brook/2".into(),
            temp_suffix: ".part".into(),
            ..EngineConfig::default()
        })
    })
}

/// What Brook asks the engine for: `conns` parts (clamped to the engine's cap) and a speed limit.
fn request(url: &Url, dir: &Path, conns: u32, limit_kbps: u64) -> DownloadRequest {
    let mut req = DownloadRequest::new(url.clone(), dir);
    let cap = u32::from(engine().config().max_connections_cap);
    req.connections = conns.clamp(1, cap) as u8;
    req.speed_limit = limit_kbps.saturating_mul(1024);
    req
}

/// The resume file beside the download, named from the link so a later launch finds it.
fn resume_file(dir: &Path, url: &str) -> PathBuf {
    dir.join(format!("{}.brook", name_from_url(url)))
}

/// A saved resume state for this exact link, if there is one.
fn load_resume(file: &Path, url: &Url) -> Option<ResumeState> {
    let s = ResumeState::from_json(&std::fs::read_to_string(file).ok()?).ok()?;
    (s.url == *url).then_some(s)
}

fn save_resume(file: &Path, s: &ResumeState) {
    let _ = std::fs::write(file, s.to_json());
}

/// Waits for an engine job, saving a durable resume file every few seconds; removes it once the
/// file is complete or cancelled.
async fn drive(h: &DownloadHandle, file: &Path) -> Result<Completed, EngineError> {
    let result = loop {
        match tokio::time::timeout(CHECKPOINT, h.wait()).await {
            Ok(r) => break r,
            Err(_) => {
                if let Some(s) = h.checkpoint().await {
                    save_resume(file, &s);
                }
            }
        }
    };
    match &result {
        Ok(_) => {
            let _ = std::fs::remove_file(file);
        }
        Err(EngineError::Cancelled) => {
            // The engine deletes the part file only once data flows; a resumed job cancelled
            // while it still asks the server keeps it, so remove the one the resume file names.
            if let Some(s) = std::fs::read_to_string(file)
                .ok()
                .and_then(|j| ResumeState::from_json(&j).ok())
            {
                if s.part_path.extension().is_some_and(|e| e == "part")
                    && s.part_path.parent() == file.parent()
                {
                    let _ = std::fs::remove_file(&s.part_path);
                }
            }
            let _ = std::fs::remove_file(file);
        }
        Err(_) => {
            if let Some(s) = h.resume_state() {
                save_resume(file, &s);
            }
        }
    }
    result
}

/// Downloads `url` into `dir` with Brook's engine, checks its SHA-256 and returns the file. Used by
/// Teko itself for on-demand parts (the local voice engine), never shown in the Brook card. A file
/// that does not match is deleted.
pub(crate) async fn fetch_checked(
    url: &str,
    sha256: &str,
    dir: &Path,
    mut progress: impl FnMut(u64),
) -> Result<PathBuf, String> {
    use prism_engine::{ChecksumAlgo, ExpectedChecksum};
    let url = Url::parse(url).map_err(|e| e.to_string())?;
    let mut req = request(&url, dir, 8, 0);
    req.checksum = Some(ExpectedChecksum {
        algo: ChecksumAlgo::Sha256,
        hex: sha256.into(),
    });
    let h = engine().start(req, None, vec![]);
    let done = loop {
        match tokio::time::timeout(Duration::from_millis(400), h.wait()).await {
            Ok(r) => break r.map_err(|e| e.to_string())?,
            Err(_) => progress(h.snapshot().downloaded),
        }
    };
    if done.checksum_ok != Some(true) {
        let _ = std::fs::remove_file(&done.path);
        return Err("checksum".into());
    }
    progress(done.size);
    Ok(done.path)
}

fn settings(app: &AppHandle) -> teko_core::settings::Settings {
    app.state::<State>()
        .0
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
}

fn push(app: &AppHandle) {
    let _ = app.emit_to(LABEL, "brook://state", views());
}

/// A guess for the badge until the server tells the real name.
fn name_from_url(url: &str) -> String {
    tauri::Url::parse(url)
        .ok()
        .and_then(|u| {
            u.path_segments()
                .and_then(|mut s| s.next_back().map(str::to_string))
        })
        .filter(|s| !s.is_empty())
        // "C:x" or reserved characters from a link would leave the folder in `dir.join`.
        .map(|s| prism_engine::filename::sanitize(&s))
        .unwrap_or_else(|| "download".into())
}

fn check_url(url: &str) -> Result<String, String> {
    let url = url.trim();
    let u = tauri::Url::parse(url).map_err(|_| teko_core::i18n::t("eng.brook.not_link"))?;
    if !matches!(u.scheme(), "http" | "https") || u.host_str().is_none() {
        return Err(teko_core::i18n::t("eng.brook.http_only"));
    }
    Ok(url.to_string())
}

fn add_job(app: &AppHandle, url: String, state: St) -> u32 {
    let id = NEXT.fetch_add(1, Relaxed);
    let name = name_from_url(&url);
    jobs().push(Job {
        id,
        url,
        name,
        state,
        handle: None,
        before: (0, 0),
        path: None,
        finished_at: None,
        sha256: None,
        checked: None,
    });
    show(app);
    ensure_ticker(app);
    id
}

/// Looks for the SHA-256 the site publishes next to the file (`<link>.sha256`, then
/// `SHA256SUMS` in the same folder) and keeps it for the check after the download (#126).
fn find_checksum(app: &AppHandle, id: u32) {
    let Some(url) = jobs()
        .iter()
        .find(|j| j.id == id && j.sha256.is_none())
        .map(|j| j.url.clone())
    else {
        return;
    };
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let name = name_from_url(&url);
        let base = url.split(['?', '#']).next().unwrap_or(&url).to_string();
        let folder = base
            .rsplit_once('/')
            .map_or(base.clone(), |(f, _)| f.to_string());
        for side in [format!("{base}.sha256"), format!("{folder}/SHA256SUMS")] {
            let Ok((_, text)) = teko_ai::get_text(&side, 64 * 1024, Duration::from_secs(5)).await
            else {
                continue;
            };
            if let Some(h) = teko_core::brook::sha256_for(&text, &name) {
                set_checksum(&app, id, h);
                return;
            }
        }
    });
}

fn set_checksum(app: &AppHandle, id: u32, hex: String) {
    let done = {
        let mut all = jobs();
        let Some(j) = all.iter_mut().find(|j| j.id == id) else {
            return;
        };
        j.sha256 = Some(hex);
        j.state == St::Done
    };
    // Found only after the file was done: check it now.
    if done {
        verify(app, id);
    }
}

/// Hashes the finished file and compares it with the site's SHA-256.
fn verify(app: &AppHandle, id: u32) {
    let Some((path, want)) = jobs()
        .iter()
        .find(|j| j.id == id)
        .and_then(|j| Some((j.path.clone()?, j.sha256.clone()?)))
    else {
        return;
    };
    let app = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let ok = sha256_file(&path).is_some_and(|got| got == want);
        if !ok {
            log("brook: a download did not match the site's checksum");
        }
        if let Some(j) = jobs().iter_mut().find(|j| j.id == id) {
            j.checked = Some(ok);
        }
        push(&app);
    });
}

fn sha256_file(path: &Path) -> Option<String> {
    use sha2::{Digest, Sha256};
    use std::io::Read;
    let mut f = std::fs::File::open(path).ok()?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let n = f.read(&mut buf).ok()?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Some(h.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

/// A page link (no file extension Brook knows): its file links become offers, with the
/// SHA-256 the page shows for each. None when it is not a page with file links.
async fn page_offers(app: &AppHandle, url: &str) -> bool {
    let Ok((ct, html)) = teko_ai::get_text(url, 2 * 1024 * 1024, Duration::from_secs(10)).await
    else {
        return false;
    };
    if !ct.contains("text/html") {
        return false;
    }
    let Ok(base) = Url::parse(url) else {
        return false;
    };
    let mut links: Vec<String> = Vec::new();
    for h in teko_core::brook::hrefs(&html) {
        let Ok(u) = base.join(&h) else { continue };
        let s = u.to_string();
        if matches!(u.scheme(), "http" | "https")
            && FILE_EXTS.contains(&teko_core::brook::link_ext(&s).as_str())
            && !links.contains(&s)
        {
            links.push(s);
        }
    }
    if links.is_empty() {
        return false;
    }
    log(&format!(
        "brook: a page offered {} files",
        links.len().min(MAX_PAGE_FILES)
    ));
    for s in links.into_iter().take(MAX_PAGE_FILES) {
        let sum = teko_core::brook::sha256_for(&html, &name_from_url(&s));
        let id = add_job(app, s, St::Offer);
        if let Some(h) = sum {
            set_checksum(app, id, h);
        }
    }
    true
}

/// Starts (or resumes) job `id` on the async runtime.
fn launch(app: &AppHandle, id: u32) {
    let s = settings(app);
    let dir = if s.brook_folder.trim().is_empty() {
        teko_win::search::downloads_folder().unwrap_or_else(|| PathBuf::from("."))
    } else {
        PathBuf::from(s.brook_folder.trim())
    };
    let (h, file) = {
        let mut all = jobs();
        let Some(j) = all.iter_mut().find(|j| j.id == id) else {
            return;
        };
        let Ok(url) = Url::parse(&j.url) else {
            return; // `check_url` already parsed it
        };
        let file = resume_file(&dir, &j.url);
        let req = request(&url, &dir, s.brook_connections, s.brook_limit_kbps);
        // `Engine::start` spawns on the current Tokio runtime.
        let rt = tauri::async_runtime::handle();
        let _in_rt = rt.inner().enter();
        let resume = load_resume(&file, &url);
        j.before = resume
            .as_ref()
            .map_or((0, 0), |r| (r.total_size.unwrap_or(0), r.downloaded()));
        let h = engine().start(req, resume, vec![]);
        j.state = St::Run;
        j.finished_at = None;
        j.handle = Some(h.clone());
        (h, file)
    };
    push(app);
    // Only once a download really starts: a copied link that is only offered asks nothing.
    find_checksum(app, id);
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let result = drive(&h, &file).await;
        finish(&app, id, &h, result);
    });
}

fn finish(app: &AppHandle, id: u32, h: &DownloadHandle, result: Result<Completed, EngineError>) {
    {
        let mut all = jobs();
        let Some(i) = all.iter().position(|j| j.id == id) else {
            return;
        };
        // A newer launch replaced this one (pause then resume): its result is stale.
        if all[i].handle.as_ref().map(DownloadHandle::id) != Some(h.id()) {
            return;
        }
        if let Some(name) = h.snapshot().file_name {
            all[i].name = name;
        }
        match result {
            Ok(done) => {
                all[i].state = St::Done;
                all[i].path = Some(done.path);
                all[i].finished_at = Some(Instant::now());
                if all[i].sha256.is_some() {
                    drop(all);
                    verify(app, id);
                    push(app);
                    return;
                }
            }
            Err(EngineError::Paused) => all[i].state = St::Paused,
            Err(EngineError::Cancelled) => {
                all.remove(i);
            }
            Err(e) => {
                // Network messages can carry the link; keep it out of teko.log.
                match &e {
                    EngineError::Network { .. } => log("brook: network error"),
                    e => log(&format!("brook: {e}")),
                }
                all[i].state = St::Failed(e.user_message());
                all[i].finished_at = Some(Instant::now());
            }
        }
    }
    push(app);
}

fn ensure_ticker(app: &AppHandle) {
    if TICKER.swap(true, Relaxed) {
        return;
    }
    let app = app.clone();
    std::thread::spawn(move || loop {
        std::thread::sleep(Duration::from_millis(400));
        if tick(&app) {
            TICKER.store(false, Relaxed);
            return;
        }
    });
}

/// Pushes the state, hides the badge when nothing is left. True when the ticker can stop.
fn tick(app: &AppHandle) -> bool {
    // Queued downloads whose time came start now.
    let due: Vec<u32> = {
        let now = unix_now();
        jobs()
            .iter()
            .filter(|j| matches!(j.state, St::Queued(t) if t <= now))
            .map(|j| j.id)
            .collect()
    };
    for id in due {
        log("brook: a queued download starts");
        launch(app, id);
    }
    let (empty, linger_over) = {
        let all = jobs();
        let live = all
            .iter()
            .any(|j| matches!(j.state, St::Run | St::Paused | St::Offer | St::Queued(_)));
        let over = !live
            && all
                .iter()
                .all(|j| j.finished_at.is_some_and(|t| t.elapsed() > LINGER));
        (all.is_empty(), over)
    };
    if empty || (linger_over && !OPEN.load(Relaxed)) {
        jobs().retain(|j| matches!(j.state, St::Run | St::Paused | St::Offer | St::Queued(_)));
        hide(app);
        return true;
    }
    push(app);
    false
}

fn window(app: &AppHandle) -> tauri::Result<WebviewWindow> {
    if let Some(w) = app.get_webview_window(LABEL) {
        return Ok(w);
    }
    crate::lock::locked(WebviewWindowBuilder::new(
        app,
        LABEL,
        WebviewUrl::App("brook.html".into()),
    ))
    .title("Teko Brook")
    .transparent(true)
    .decorations(false)
    .always_on_top(true)
    .skip_taskbar(true)
    .shadow(false)
    .resizable(false)
    .focused(false)
    .visible(false)
    .inner_size(100.0, 110.0)
    .build()
}

fn show(app: &AppHandle) {
    let app = app.clone();
    // Building a window on the main thread deadlocks WebView2.
    std::thread::spawn(move || match window(&app) {
        Ok(w) => {
            place(&app, &w, 100.0, 110.0);
            let _ = w.show();
            push(&app);
        }
        Err(e) => log(&format!("brook window failed: {e}")),
    });
}

fn hide(app: &AppHandle) {
    OPEN.store(false, Relaxed);
    if let Some(w) = app.get_webview_window(LABEL) {
        let _ = w.hide();
    }
}

/// The bottom corner on the side away from Pebble, so the two never overlap.
fn place(app: &AppHandle, win: &WebviewWindow, w: f64, h: f64) {
    let scale = win.scale_factor().unwrap_or(1.0);
    let area = primary_work_area();
    let (pw, ph, m) = (
        (w * scale).round() as i32,
        (h * scale).round() as i32,
        (MARGIN * scale).round() as i32,
    );
    let pebble_right = matches!(settings(app).dock, Corner::BottomRight | Corner::TopRight);
    let x = if pebble_right {
        area.left + m
    } else {
        area.right - pw - m
    };
    let _ = win.set_size(PhysicalSize::new(pw as u32, ph as u32));
    let _ = win.set_position(PhysicalPosition::new(x, area.bottom - ph - m));
}

#[tauri::command]
pub fn brook_state() -> Vec<JobView> {
    views()
}

/// Start a download from a link (pasted, or picked from a selection).
#[tauri::command]
pub fn brook_add(app: AppHandle, url: String) -> Result<(), String> {
    let url = check_url(&url)?;
    // A page (no file extension Brook knows) may list files: offer them instead (#126).
    if !FILE_EXTS.contains(&teko_core::brook::link_ext(&url).as_str()) {
        tauri::async_runtime::spawn(async move {
            if !page_offers(&app, &url).await {
                add_direct(&app, url);
            }
        });
        return Ok(());
    }
    add_direct(&app, url);
    Ok(())
}

fn add_direct(app: &AppHandle, url: String) {
    if jobs()
        .iter()
        .any(|j| j.url == url && matches!(j.state, St::Run | St::Paused))
    {
        show(app);
        return;
    }
    let id = add_job(app, url, St::Run);
    crate::sfx::play(app, Sfx::Pick);
    launch(app, id);
}

/// "Tonight": an offered or paused download starts at Settings > Brook's night time (#126).
#[tauri::command]
pub fn brook_later(app: AppHandle, id: u32) {
    let at = settings(&app).brook_night_at;
    let when =
        teko_core::remind::next_at(unix_now(), teko_win::control::local_seconds_of_day(), &at)
            .or_else(|| {
                teko_core::remind::next_at(
                    unix_now(),
                    teko_win::control::local_seconds_of_day(),
                    "01:00",
                )
            })
            .unwrap_or(unix_now());
    if let Some(j) = jobs()
        .iter_mut()
        .find(|j| j.id == id && matches!(j.state, St::Offer | St::Paused))
    {
        j.state = St::Queued(when);
    }
    push(&app);
}

fn unix_now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

/// Says yes to an offered link.
#[tauri::command]
pub fn brook_accept(app: AppHandle, id: u32) {
    if jobs()
        .iter()
        .any(|j| j.id == id && matches!(j.state, St::Offer | St::Queued(_)))
    {
        launch(&app, id);
    }
}

#[tauri::command]
pub fn brook_pause(id: u32) {
    if let Some(h) = jobs()
        .iter()
        .find(|j| j.id == id && j.state == St::Run)
        .and_then(|j| j.handle.as_ref())
    {
        h.request_pause();
    }
}

#[tauri::command]
pub fn brook_resume(app: AppHandle, id: u32) {
    if jobs()
        .iter()
        .any(|j| j.id == id && matches!(j.state, St::Paused | St::Failed(_)))
    {
        launch(&app, id);
    }
}

/// Stops a running download and removes its leftovers; removes finished, failed and offered rows from the list.
#[tauri::command]
pub fn brook_cancel(app: AppHandle, id: u32) {
    {
        let mut all = jobs();
        let Some(i) = all.iter().position(|j| j.id == id) else {
            return;
        };
        if let (St::Run, Some(h)) = (&all[i].state, &all[i].handle) {
            h.cancel(true);
            return; // `finish` removes it once the engine has cleaned up
        }
        all.remove(i);
    }
    push(&app);
}

/// Opens Explorer on the finished file.
#[tauri::command]
pub fn brook_reveal(id: u32) {
    let path = jobs()
        .iter()
        .find(|j| j.id == id)
        .and_then(|j| j.path.clone());
    if let Some(p) = path {
        let _ = std::process::Command::new("explorer")
            .arg(format!("/select,{}", p.display()))
            .spawn();
    }
}

/// The page sets its size (the badge alone, or the card open) and the window follows, anchored to its corner.
#[tauri::command]
pub fn brook_resize(app: AppHandle, w: f64, h: f64, open: bool) {
    OPEN.store(open, Relaxed);
    if let Some(win) = app.get_webview_window(LABEL) {
        place(&app, &win, w, h);
    }
}

/// Clears finished rows and hides the badge when nothing is running.
#[tauri::command]
pub fn brook_close(app: AppHandle) {
    jobs().retain(|j| matches!(j.state, St::Run | St::Paused));
    if jobs().is_empty() {
        hide(&app);
    } else {
        OPEN.store(false, Relaxed);
        push(&app);
    }
}

/// The shortcut: the card opens with the link field focused, or closes when it is already open.
pub fn toggle_entry(app: &AppHandle) {
    let visible = app
        .get_webview_window(LABEL)
        .and_then(|w| w.is_visible().ok())
        .unwrap_or(false);
    if visible && OPEN.load(Relaxed) {
        let _ = app.emit_to(LABEL, "brook://close", ());
        return;
    }
    // An open page gets the event; a window still loading asks with `brook_take_open`.
    WANT_OPEN.store(app.get_webview_window(LABEL).is_none(), Relaxed);
    let app = app.clone();
    // Building a window on the main thread deadlocks WebView2.
    std::thread::spawn(move || match window(&app) {
        Ok(w) => {
            place(&app, &w, 100.0, 110.0);
            let _ = w.show();
            let _ = w.set_focus();
            let _ = app.emit_to(LABEL, "brook://open", ());
            push(&app);
        }
        Err(e) => log(&format!("brook window failed: {e}")),
    });
}

/// A page that has just loaded asks whether the shortcut opened it.
#[tauri::command]
pub fn brook_take_open() -> bool {
    WANT_OPEN.swap(false, Relaxed)
}

/// Offers a download when a link to a file is copied (off by default, Settings > General).
pub fn watch_clipboard(app: &AppHandle) {
    let app = app.clone();
    std::thread::spawn(move || {
        let mut seen = teko_win::clipboard::sequence();
        loop {
            std::thread::sleep(Duration::from_millis(900));
            let now = teko_win::clipboard::sequence();
            if now == seen {
                continue;
            }
            seen = now;
            if !settings(&app).brook_watch_clipboard {
                continue;
            }
            let Ok(Some(text)) = teko_win::clipboard::get_text() else {
                continue;
            };
            let Some(url) = file_link(&text) else {
                continue;
            };
            if jobs().iter().any(|j| j.url == url) {
                continue;
            }
            add_job(&app, url, St::Offer);
        }
    });
}

/// A single http(s) link whose path ends in a file type worth downloading.
fn file_link(text: &str) -> Option<String> {
    let t = text.trim();
    if t.is_empty() || t.len() > 2000 || t.contains(char::is_whitespace) {
        return None;
    }
    let url = check_url(t).ok()?;
    let path = tauri::Url::parse(&url).ok()?.path().to_ascii_lowercase();
    let ext = path.rsplit('.').next()?;
    FILE_EXTS.contains(&ext).then_some(url)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_file_links_are_offered() {
        assert!(file_link("https://example.com/a/b/ubuntu.ISO").is_some());
        assert!(file_link("  https://example.com/x.zip?token=1 \n").is_some());
        assert!(file_link("https://example.com/page").is_none());
        assert!(file_link("https://example.com/a.zip and more").is_none());
        assert!(file_link("ftp://example.com/a.zip").is_none());
        assert!(file_link("not a link.zip").is_none());
    }

    #[test]
    fn guessed_names() {
        assert_eq!(name_from_url("https://x.org/dir/file.7z?a=1"), "file.7z");
        assert_eq!(name_from_url("https://x.org/"), "download");
        // A link's last part must never lead the resume file out of the download folder.
        let dir = Path::new(r"C:\Users\me\Downloads");
        for evil in [
            "https://x.org/C:evil",
            "https://x.org/a/C:%5Cx",
            "https://x.org/..%5C..%5Cx",
        ] {
            let f = resume_file(dir, evil);
            assert_eq!(f.parent(), Some(dir), "{evil} -> {}", f.display());
        }
    }

    #[test]
    fn notes_say_what_the_engine_is_doing() {
        let snap = |state, active, speed, resumable| ProgressSnapshot {
            state,
            downloaded: 0,
            total: None,
            speed,
            eta: None,
            active_connections: active,
            target_connections: 0,
            resumable,
            file_name: None,
            path: None,
            final_url: None,
            elapsed: Duration::ZERO,
            segments: Vec::new(),
        };
        use DownloadState::*;
        assert_eq!(note(&snap(Probing, 0, 0, true)), "Asking the server");
        assert_eq!(
            note(&snap(Downloading, 0, 0, true)),
            "Waiting for the server"
        );
        assert_eq!(note(&snap(Downloading, 4, 9, true)), "");
        assert_eq!(
            note(&snap(Downloading, 1, 9, false)),
            "This server sends one stream only"
        );
        assert_eq!(note(&snap(Finalizing, 0, 0, true)), "Checking the file");
    }

    /// Real HTTPS through the same engine and TLS setup as the app (needs internet: `--ignored`).
    #[test]
    #[ignore]
    fn real_https_download() {
        use prism_engine::{ChecksumAlgo, ExpectedChecksum};
        tauri::async_runtime::block_on(async {
            let link = "https://nodejs.org/dist/v22.11.0/node-v22.11.0-x64.msi";
            let url = Url::parse(link).unwrap();
            let dir = std::env::temp_dir().join(format!("teko-brook-net-{}", std::process::id()));
            std::fs::create_dir_all(&dir).unwrap();
            let mut req = request(&url, &dir, 16, 0);
            req.checksum = Some(ExpectedChecksum {
                algo: ChecksumAlgo::Sha256,
                hex: "9eea480bd30c98ae11a97cb89a9278235cbbbd03c171ee5e5198bd86b7965b4b".into(),
            });
            let h = engine().start(req, None, vec![]);
            let r = drive(&h, &resume_file(&dir, link)).await;
            let s = h.snapshot();
            eprintln!(
                "result {r:?} parts {} state {:?}",
                s.segments.len(),
                s.state
            );
            let done = r.unwrap();
            assert_eq!(done.checksum_ok, Some(true));
            let _ = std::fs::remove_dir_all(&dir);
        });
    }

    /// Parts, pause, a "restart" from the resume file only, then bytes and SHA-256 checked.
    #[test]
    fn downloads_in_parts_and_resumes_from_the_file() {
        use prism_engine::{ChecksumAlgo, ExpectedChecksum};
        use prism_testserver::{expected_bytes, expected_sha256, TestServer};
        const SIZE: u64 = 16 << 20;
        tauri::async_runtime::block_on(async {
            let srv = TestServer::start(Default::default()).await.unwrap();
            let link = srv.url(&format!("/file/big.bin?size={SIZE}&seed=5&throttle=2M"));
            let url = Url::parse(&link).unwrap();
            let dir = std::env::temp_dir().join(format!("teko-brook-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            let file = resume_file(&dir, &link);
            let mut req = request(&url, &dir, 4, 0);
            assert_eq!(
                request(&url, &dir, 500, 0).connections,
                32,
                "clamped to the cap"
            );
            req.checksum = Some(ExpectedChecksum {
                algo: ChecksumAlgo::Sha256,
                hex: expected_sha256(5, SIZE),
            });

            let h = engine().start(req.clone(), None, vec![]);
            let mut parts = 0;
            while h.snapshot().downloaded < SIZE / 4 {
                parts = parts.max(h.snapshot().active_connections);
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
            h.request_pause();
            assert!(matches!(drive(&h, &file).await, Err(EngineError::Paused)));
            assert!(parts > 1, "used {parts} connections");

            let saved = load_resume(&file, &url).expect("resume file written on pause");
            assert!(saved.downloaded() > 0);
            let h = engine().start(req, Some(saved), vec![]);
            let done = drive(&h, &file).await.unwrap();
            assert_eq!(done.checksum_ok, Some(true));
            assert_eq!(done.size, SIZE);
            assert!(done.transferred < SIZE, "resumed, not restarted");
            assert_eq!(
                std::fs::read(&done.path).unwrap(),
                expected_bytes(5, 0..SIZE)
            );
            assert!(!file.exists(), "resume file removed when done");
            let _ = std::fs::remove_dir_all(&dir);
        });
    }

    /// Cancel right after resuming (engine still asking the server) leaves no files behind.
    #[test]
    fn cancel_while_resuming_removes_the_part_file() {
        use prism_testserver::TestServer;
        tauri::async_runtime::block_on(async {
            let srv = TestServer::start(Default::default()).await.unwrap();
            let link = srv.url("/file/c.bin?size=8M&seed=2&throttle=1M&ttfb_ms=400");
            let url = Url::parse(&link).unwrap();
            let dir = std::env::temp_dir().join(format!("teko-brook-c-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            let file = resume_file(&dir, &link);
            let h = engine().start(request(&url, &dir, 4, 0), None, vec![]);
            while h.snapshot().downloaded < 1 << 20 {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
            h.request_pause();
            assert!(matches!(drive(&h, &file).await, Err(EngineError::Paused)));
            let saved = load_resume(&file, &url).unwrap();
            let part = saved.part_path.clone();
            assert!(part.exists());

            let h = engine().start(request(&url, &dir, 4, 0), Some(saved), vec![]);
            h.cancel(true);
            assert!(matches!(
                drive(&h, &file).await,
                Err(EngineError::Cancelled)
            ));
            assert!(!part.exists(), "part file removed");
            assert!(!file.exists(), "resume file removed");
            let _ = std::fs::remove_dir_all(&dir);
        });
    }
}
