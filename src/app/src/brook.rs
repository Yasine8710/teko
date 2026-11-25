//! Brook: fast downloads in parts. A small badge (Pebble inside a progress ring) in a screen corner;
//! click it for a card with the downloads. The engine is `teko-fetch`.

use crate::{log, State};
use serde::Serialize;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tauri::{
    AppHandle, Emitter, Manager, PhysicalPosition, PhysicalSize, WebviewUrl, WebviewWindow,
    WebviewWindowBuilder,
};
use teko_core::settings::Corner;
use teko_core::sfx::Sfx;
use teko_fetch::{Options, Outcome, Shared};
use teko_pebble::window::primary_work_area;

const LABEL: &str = "brook";
/// Margin from the screen edge, CSS pixels.
const MARGIN: f64 = 14.0;
/// How long the badge stays after the last download ended and the card is closed.
const LINGER: Duration = Duration::from_secs(12);
/// Links to these kinds of file are offered when copied.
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
}

struct Job {
    id: u32,
    url: String,
    name: String,
    state: St,
    shared: Arc<Shared>,
    path: Option<PathBuf>,
    speed: f64,
    last_bytes: u64,
    last_at: Instant,
    finished_at: Option<Instant>,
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
}

fn views() -> Vec<JobView> {
    jobs()
        .iter()
        .rev()
        .map(|j| {
            let p = &j.shared.progress;
            let (total, done) = (p.total.load(Relaxed), p.done.load(Relaxed));
            let (state, error) = match &j.state {
                St::Run => ("run", String::new()),
                St::Paused => ("paused", String::new()),
                St::Done => ("done", String::new()),
                St::Failed(e) => ("failed", e.clone()),
                St::Offer => ("offer", String::new()),
            };
            JobView {
                id: j.id,
                name: j.name.clone(),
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
                speed: if j.state == St::Run { j.speed } else { 0.0 },
                conns: p.conns.load(Relaxed),
                note: p.note.lock().unwrap_or_else(|e| e.into_inner()).clone(),
            }
        })
        .collect()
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
        .unwrap_or_else(|| "download".into())
}

fn check_url(url: &str) -> Result<String, String> {
    let url = url.trim();
    let u = tauri::Url::parse(url).map_err(|_| "That is not a link".to_string())?;
    if !matches!(u.scheme(), "http" | "https") || u.host_str().is_none() {
        return Err("Brook downloads http and https links".into());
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
        shared: Arc::new(Shared::default()),
        path: None,
        speed: 0.0,
        last_bytes: 0,
        last_at: Instant::now(),
        finished_at: None,
    });
    show(app);
    ensure_ticker(app);
    id
}

/// Starts (or resumes) job `id` on the async runtime.
fn launch(app: &AppHandle, id: u32) {
    let s = settings(app);
    let (url, sh) = {
        let mut all = jobs();
        let Some(j) = all.iter_mut().find(|j| j.id == id) else {
            return;
        };
        j.state = St::Run;
        j.finished_at = None;
        j.shared = Arc::new(Shared::default());
        (j.url.clone(), j.shared.clone())
    };
    sh.control.set_limit_kbps(s.brook_limit_kbps);
    let dir = if s.brook_folder.trim().is_empty() {
        teko_win::search::downloads_folder().unwrap_or_else(|| PathBuf::from("."))
    } else {
        PathBuf::from(s.brook_folder.trim())
    };
    let opt = Options {
        connections: s.brook_connections.clamp(1, teko_fetch::MAX_CONNECTIONS),
        ..Options::default()
    };
    push(app);
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let result = match teko_fetch::client() {
            Ok(c) => teko_fetch::download(&c, &url, &dir, &opt, &sh).await,
            Err(e) => Err(teko_fetch::Error::from(e)),
        };
        finish(&app, id, &sh, result);
    });
}

fn finish(app: &AppHandle, id: u32, sh: &Arc<Shared>, result: Result<Outcome, teko_fetch::Error>) {
    {
        let mut all = jobs();
        let Some(i) = all.iter().position(|j| j.id == id) else {
            return;
        };
        // A newer launch replaced this one (pause then resume): its result is stale.
        if !Arc::ptr_eq(&all[i].shared, sh) {
            return;
        }
        let name = sh
            .progress
            .name
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        if !name.is_empty() {
            all[i].name = name;
        }
        match result {
            Ok(Outcome::Done(p)) => {
                all[i].state = St::Done;
                all[i].path = Some(p);
                all[i].finished_at = Some(Instant::now());
            }
            Ok(Outcome::Paused) => all[i].state = St::Paused,
            Ok(Outcome::Cancelled) => {
                all.remove(i);
            }
            Err(e) => {
                log(&format!("brook: {e}"));
                all[i].state = St::Failed(e.to_string());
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

/// Updates speeds, pushes the state, hides the badge when nothing is left. True when the ticker can stop.
fn tick(app: &AppHandle) -> bool {
    let (empty, linger_over) = {
        let mut all = jobs();
        for j in all.iter_mut().filter(|j| j.state == St::Run) {
            let done = j.shared.progress.done.load(Relaxed);
            let dt = j.last_at.elapsed().as_secs_f64().max(0.001);
            let now = done.saturating_sub(j.last_bytes) as f64 / dt;
            j.speed = if j.speed == 0.0 {
                now
            } else {
                j.speed * 0.6 + now * 0.4
            };
            j.last_bytes = done;
            j.last_at = Instant::now();
        }
        let live = all
            .iter()
            .any(|j| matches!(j.state, St::Run | St::Paused | St::Offer));
        let over = !live
            && all
                .iter()
                .all(|j| j.finished_at.is_some_and(|t| t.elapsed() > LINGER));
        (all.is_empty(), over)
    };
    if empty || (linger_over && !OPEN.load(Relaxed)) {
        jobs().retain(|j| matches!(j.state, St::Run | St::Paused | St::Offer));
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
    if jobs()
        .iter()
        .any(|j| j.url == url && matches!(j.state, St::Run | St::Paused))
    {
        show(&app);
        return Ok(());
    }
    let id = add_job(&app, url, St::Run);
    crate::sfx::play(&app, Sfx::Pick);
    launch(&app, id);
    Ok(())
}

/// Says yes to an offered link.
#[tauri::command]
pub fn brook_accept(app: AppHandle, id: u32) {
    if jobs().iter().any(|j| j.id == id && j.state == St::Offer) {
        launch(&app, id);
    }
}

#[tauri::command]
pub fn brook_pause(id: u32) {
    if let Some(j) = jobs().iter().find(|j| j.id == id && j.state == St::Run) {
        j.shared.control.pause();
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
        if all[i].state == St::Run {
            all[i].shared.control.cancel();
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
    }
}
