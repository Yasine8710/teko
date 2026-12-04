//! Finder: describe a file, Pebble finds it. The file list is in memory (`teko_win::index`);
//! plain words search it at once, a description costs one AI call that turns it into filters.

use crate::{bubble, log, State};
use serde::Serialize;
use std::path::Path;
use std::sync::Mutex;
use std::time::Instant;
use tauri::{
    AppHandle, Manager, PhysicalPosition, PhysicalSize, WebviewUrl, WebviewWindow,
    WebviewWindowBuilder, WindowEvent,
};
use teko_ai::agent as ai;
use teko_ai::CancellationToken;
use teko_core::find::{self, FindQuery};
use teko_core::sfx::Sfx;
use teko_pebble::window::work_area_at;

const LABEL: &str = "finder";
/// CSS pixels.
const W: f64 = 720.0;
const H: f64 = 600.0;
const TOP: f64 = 70.0;
const LIMIT: usize = 30;
/// How long a search inside files may wait for Windows Search.
const CONTENT_WAIT: std::time::Duration = std::time::Duration::from_millis(1500);

/// The AI call of the search now running, so a newer search can cancel it.
static AI_CALL: Mutex<Option<CancellationToken>> = Mutex::new(None);

fn settings(app: &AppHandle) -> teko_core::settings::Settings {
    app.state::<State>()
        .0
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
}

fn window(app: &AppHandle) -> tauri::Result<WebviewWindow> {
    if let Some(w) = app.get_webview_window(LABEL) {
        return Ok(w);
    }
    let w = crate::lock::locked(WebviewWindowBuilder::new(
        app,
        LABEL,
        WebviewUrl::App("finder.html".into()),
    ))
    .title("Teko Finder")
    .transparent(true)
    .decorations(false)
    .always_on_top(true)
    .skip_taskbar(true)
    .shadow(false)
    .resizable(false)
    .visible(false)
    .inner_size(W, H)
    .build()?;
    // Clicking elsewhere closes it, like the other Teko cards.
    let hide = w.clone();
    w.on_window_event(move |e| {
        if matches!(e, WindowEvent::Focused(false)) {
            let _ = hide.hide();
        }
    });
    Ok(w)
}

/// The shortcut and the ring: opens Finder, or closes it when it is already open.
pub fn toggle(app: &AppHandle) {
    let open = app
        .get_webview_window(LABEL)
        .and_then(|w| w.is_visible().ok())
        .unwrap_or(false);
    if open {
        close(app);
    } else {
        show(app);
    }
}

fn show(app: &AppHandle) {
    let s = settings(app);
    let win = match window(app) {
        Ok(w) => w,
        Err(e) => return log(&format!("finder window failed: {e}")),
    };
    if !s.find_enabled {
        // Switched off in Settings: say so in the page instead of staying silent.
        place(&win);
        let _ = win.show();
        let _ = win.set_focus();
        let _ = tauri::Emitter::emit_to(app, LABEL, "finder://off", ());
        return;
    }
    teko_win::index::refresh(false);
    place(&win);
    crate::sfx::play(app, Sfx::ListenStart);
    let _ = win.show();
    let _ = win.set_focus();
    let _ = tauri::Emitter::emit_to(app, LABEL, "finder://open", ());
}

/// Top centre of the screen the cursor is on.
fn place(win: &WebviewWindow) {
    let scale = win.scale_factor().unwrap_or(1.0);
    let (cx, cy) = teko_pebble::window::cursor_pos();
    let area = work_area_at(cx, cy);
    let w = (W * scale).round() as i32;
    let x = area.left + ((area.right - area.left) - w) / 2;
    let y = area.top + (TOP * scale).round() as i32;
    let _ = win.set_size(PhysicalSize::new(w as u32, (H * scale).round() as u32));
    let _ = win.set_position(PhysicalPosition::new(x, y));
}

pub fn close(app: &AppHandle) {
    if let Some(w) = app.get_webview_window(LABEL) {
        let _ = w.hide();
    }
    if let Some(t) = AI_CALL.lock().unwrap_or_else(|e| e.into_inner()).take() {
        t.cancel();
    }
}

/// The ring's "Finder" choice: the bubble steps aside and Finder opens.
#[tauri::command]
pub fn finder_open(app: AppHandle) {
    bubble::close_with(&app, false);
    crate::lock::off_callback(move || show(&app));
}

#[tauri::command]
pub fn finder_close(app: AppHandle) {
    close(&app);
}

#[derive(Serialize)]
pub struct Row {
    path: String,
    name: String,
    dir: String,
    ext: String,
    size: u64,
    modified: i64,
    why: Vec<String>,
}

#[derive(Serialize)]
pub struct Found {
    rows: Vec<Row>,
    /// Milliseconds the local search took.
    ms: u64,
    /// Milliseconds the AI took to understand the description; 0 when it was not asked.
    ai_ms: u64,
    /// Files in the list and whether it is still being built.
    known: usize,
    scanning: bool,
    /// A short note key for the page ("ai_failed", "no_key"), or empty.
    note: &'static str,
}

fn run(q: &FindQuery) -> (Vec<Row>, u64) {
    let t = Instant::now();
    let now = teko_win::index::now_secs();
    let rows = teko_win::index::with_entries(|entries| {
        find::search(entries, q, now, LIMIT)
            .into_iter()
            .map(|h| {
                let e = &entries[h.index];
                let cut = e.path.len() - e.name.len();
                Row {
                    path: e.path.clone(),
                    name: e.name.clone(),
                    dir: e.path[..cut].trim_end_matches(['\\', '/']).to_string(),
                    ext: e.ext.clone(),
                    size: e.size,
                    modified: e.modified,
                    why: h.why,
                }
            })
            .collect()
    });
    (rows, t.elapsed().as_millis() as u64)
}

/// Files whose contents hold the words (#125), from Windows Search's own index of contents
/// (Office files and text; PDFs where Windows has a PDF filter), not already in `have`.
/// Each shows the sentence that matched when Teko can read the file itself.
fn inside(q: &FindQuery, have: &[String], limit: usize) -> Vec<Row> {
    let words = find::content_words(q);
    if words.is_empty() {
        return Vec::new();
    }
    let Some(hits) = teko_win::search::find_indexed(&words, limit, CONTENT_WAIT) else {
        log("finder: Windows Search did not answer in time");
        return Vec::new();
    };
    hits.into_iter()
        .filter(|h| h.kind == teko_win::search::Kind::File)
        .filter_map(|h| {
            let path = h.path.to_string_lossy().to_string();
            let ext = h
                .path
                .extension()
                .map(|e| e.to_string_lossy().to_lowercase())
                .unwrap_or_default();
            if have.contains(&path) || !q.accepts_ext(&ext) {
                return None;
            }
            let meta = std::fs::metadata(&h.path).ok()?;
            let modified = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map_or(0, |d| d.as_secs() as i64);
            if q.after.is_some_and(|a| modified < a) || q.before.is_some_and(|b| modified >= b) {
                return None;
            }
            let why =
                match readable_text(&h.path, &ext, meta.len()).and_then(|t| find::snippet(&t, q)) {
                    Some(s) => format!("inside: \u{201c}{s}\u{201d}"),
                    None => "inside the file".into(),
                };
            let dir = h
                .path
                .parent()
                .map(|p| p.to_string_lossy().to_string())
                .unwrap_or_default();
            Some(Row {
                name: h.name,
                dir,
                ext,
                size: meta.len(),
                modified,
                why: vec![why],
                path,
            })
        })
        .collect()
}

/// The text of a file Teko can read itself (Office files, plain text), small ones only.
fn readable_text(path: &Path, ext: &str, size: u64) -> Option<String> {
    if size > 5 * 1024 * 1024 {
        return None;
    }
    match ext {
        "txt" | "md" | "csv" | "log" | "json" | "html" | "htm" | "xml" => std::fs::read(path)
            .ok()
            .map(|b| String::from_utf8_lossy(&b).into_owned()),
        "docx" | "xlsx" | "pptx" => {
            teko_core::office::extract(ext, &std::fs::read(path).ok()?).ok()
        }
        _ => None,
    }
}

/// Searches. `describe` false: the words as typed, answered at once. True: the AI first turns
/// the sentence into filters; if it cannot, the plain words are searched and a note says so.
#[tauri::command]
pub async fn finder_search(app: AppHandle, text: String, describe: bool) -> Found {
    let text: String = text.chars().take(300).collect();
    let (known, scanning, _) = teko_win::index::status();
    let mut note = "";
    let mut ai_ms = 0;
    let mut query = FindQuery::words(&text);
    if describe && !text.trim().is_empty() {
        let t = Instant::now();
        match understand(&app, &text).await {
            Ok(q) => {
                query = q;
                ai_ms = t.elapsed().as_millis() as u64;
            }
            Err(n) => note = n,
        }
    }
    let (mut rows, mut ms) = run(&query);
    if describe && rows.len() < LIMIT {
        let t = Instant::now();
        let (q, have) = (
            query.clone(),
            rows.iter().map(|r| r.path.clone()).collect::<Vec<_>>(),
        );
        let more = tauri::async_runtime::spawn_blocking(move || inside(&q, &have, LIMIT))
            .await
            .unwrap_or_default();
        rows.extend(more.into_iter().take(LIMIT - rows.len()));
        ms += t.elapsed().as_millis() as u64;
    }
    Found {
        rows,
        ms,
        ai_ms,
        known,
        scanning,
        note,
    }
}

async fn understand(app: &AppHandle, text: &str) -> Result<FindQuery, &'static str> {
    let s = settings(app);
    if s.provider != "gemini" {
        return Err("ai_unsupported");
    }
    let cfg = bubble::ai_config(&s).map_err(|_| "no_key")?;
    let token = CancellationToken::new();
    if let Some(old) = AI_CALL
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .replace(token.clone())
    {
        old.cancel();
    }
    let today = find::day_string(teko_win::index::now_secs());
    let calls = ai::plan(
        &cfg,
        &find::system(&today),
        &find::declarations(),
        ai::Input::Text(text),
        &token,
    )
    .await
    .map_err(|e| {
        log(&format!("finder understanding failed: {e:?}"));
        "ai_failed"
    })?;
    let q = calls
        .iter()
        .find(|c| c.name == "find_files")
        .map(|c| FindQuery::from_args(&c.args))
        .ok_or("ai_failed")?;
    // Nothing usable in the answer: search the words as typed instead.
    if q == FindQuery::default() {
        return Err("ai_failed");
    }
    Ok(q)
}

/// Open, show in folder, or copy the path of a result. Only paths the list holds are accepted.
#[tauri::command]
pub fn finder_act(app: AppHandle, path: String, action: String) -> Result<(), String> {
    let known = teko_win::index::with_entries(|es| es.iter().any(|e| e.path == path));
    if !known {
        return Err("That file is not in the list any more.".into());
    }
    let p = Path::new(&path);
    match action.as_str() {
        "open" => teko_win::control::open_file(p).map(|_| ())?,
        "reveal" => teko_win::control::reveal(p).map(|_| ())?,
        "copy" => teko_win::clipboard::set_text(&path)
            .map_err(|_| "Windows would not copy.".to_string())?,
        _ => return Err("unknown action".into()),
    }
    crate::sfx::play(&app, Sfx::step(0));
    if action != "copy" {
        close(&app);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_window_has_room_for_the_pill_and_a_list() {
        const { assert!(W >= 600.0 && H >= 520.0 && TOP < 200.0) };
    }
}
