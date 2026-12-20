//! Kumo drop: files dragged onto Kumo. Kumo's own window notices the drag (OLE, in
//! `teko_pebble::drop`); this file then shows the drop page (`drop.html`) around Kumo. The page
//! takes the drag over (Tauri's drag-drop events), draws the ring and the catch, and calls back
//! here for the file work. Shred and Tidy keep an undo window; Shred sends to the Recycle Bin when it ends.

use crate::{log, pebble, State};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;
use tauri::{
    AppHandle, Emitter, Manager, PhysicalPosition, PhysicalSize, WebviewUrl, WebviewWindow,
    WebviewWindowBuilder,
};
use teko_core::drop::{self as core, Kind, Pick};
use teko_core::life::Gesture;
use teko_core::settings::Settings;
use teko_pebble::drop::Drag;
use teko_pebble::window::{cursor_pos, work_area_at};
use teko_pebble::Mood;

const LABEL: &str = "drop";
/// How far the page reaches from Kumo's centre, in CSS pixels (ring, labels, the picks card).
const REACH: f64 = 400.0;

/// What the page needs to draw around Kumo. It asks for it on load too (earlier events are lost).
#[derive(Clone, Default, Serialize)]
pub struct Scene {
    /// Kumo's centre and size inside the page, CSS pixels.
    kumo: (f64, f64, f64),
    /// Radians (screen axes) from Kumo toward the middle of its screen: the ring fans that way.
    toward: f64,
    /// Action ids in ring order: built-ins and the person's own (`own1`..).
    ring: Vec<String>,
    /// The person's own actions in the ring: id, name and kind ("ai" or "open").
    own: Vec<OwnView>,
    /// New names for built-ins (id -> name).
    names: std::collections::BTreeMap<String, String>,
    catch: &'static str,
    undo: u32,
    /// Dropped straight on Kumo before the page was up: the page asks Kumo about them.
    dropped: Vec<String>,
}

#[derive(Clone, Serialize)]
struct OwnView {
    id: String,
    name: String,
    kind: String,
}

static SCENE: Mutex<Option<Scene>> = Mutex::new(None);
/// What was really dragged onto Kumo, seen by Rust (Kumo's drop target or the drop page's
/// window). File work is done only on these: the page alone never names what to touch.
static DRAGGED: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());

fn was_dragged(paths: &[PathBuf]) -> bool {
    let d = lock(&DRAGGED);
    paths.iter().all(|p| d.contains(p))
}

/// A Shred or Tidy that can still be undone. Shreds are listed on disk so a quit or crash in the
/// undo window still finishes them at the next start.
#[derive(Clone, Serialize, Deserialize)]
struct Pending {
    id: u64,
    shred: bool,
    from: PathBuf,
    to: PathBuf,
}

static PENDING: Mutex<Vec<Pending>> = Mutex::new(Vec::new());

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn settings(app: &AppHandle) -> Settings {
    lock(&app.state::<State>().0).clone()
}

fn store() -> PathBuf {
    if let Some(dir) = teko_core::settings::portable_dir() {
        return dir.join("drop-pending.json");
    }
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    base.join("Teko").join("drop-pending.json")
}

fn save_pending(list: &[Pending]) {
    let shreds: Vec<&Pending> = list.iter().filter(|p| p.shred).collect();
    let f = store();
    let res = if shreds.is_empty() {
        std::fs::remove_file(&f).or_else(|e| {
            if e.kind() == std::io::ErrorKind::NotFound {
                Ok(())
            } else {
                Err(e)
            }
        })
    } else {
        std::fs::create_dir_all(f.parent().unwrap())
            .and_then(|_| std::fs::write(&f, serde_json::to_vec(&shreds).unwrap_or_default()))
    };
    if let Err(e) = res {
        log(&format!("drop pending list not saved: {e}"));
    }
}

/// Shreds whose undo window was cut short by a quit or a crash are finished now.
fn finish_leftovers() {
    let Ok(bytes) = std::fs::read(store()) else {
        return;
    };
    let list: Vec<Pending> = serde_json::from_slice(&bytes).unwrap_or_default();
    for p in list.iter().filter(|p| p.shred && p.to.exists()) {
        recycle_shred(p);
    }
    save_pending(&[]);
}

fn window(app: &AppHandle) -> tauri::Result<WebviewWindow> {
    if let Some(w) = app.get_webview_window(LABEL) {
        return Ok(w);
    }
    crate::lock::locked(WebviewWindowBuilder::new(
        app,
        LABEL,
        WebviewUrl::App("drop.html".into()),
    ))
    .title("Kumo drop")
    .transparent(true)
    .decorations(false)
    .always_on_top(true)
    .skip_taskbar(true)
    .shadow(false)
    .resizable(false)
    .visible(false)
    .focusable(false)
    .inner_size(REACH, REACH)
    .build()
    .inspect(|w| {
        w.on_window_event(|e| {
            if let tauri::WindowEvent::DragDrop(
                tauri::DragDropEvent::Enter { paths, .. }
                | tauri::DragDropEvent::Drop { paths, .. },
            ) = e
            {
                *lock(&DRAGGED) = paths.clone();
            }
        });
    })
}

/// At start: finish leftover shreds, then follow the settings.
pub fn start(app: &AppHandle, s: &Settings) {
    std::thread::spawn(finish_leftovers);
    apply(app, s);
}

/// Kumo takes file drags only while Settings > Kumo says so. The page is built ahead, on a
/// worker thread (building a window on the main thread can hang Teko), so a drag finds it ready.
pub fn apply(app: &AppHandle, s: &Settings) {
    let on = s.pebble_drop;
    if on {
        let a = app.clone();
        std::thread::spawn(move || {
            if let Err(e) = window(&a) {
                log(&format!("drop window failed: {e}"));
            }
        });
    }
    let a = app.clone();
    let _ = app.run_on_main_thread(move || {
        let hook = on.then(|| {
            let a = a.clone();
            Box::new(move |d| on_drag(&a, d)) as Box<dyn Fn(Drag)>
        });
        pebble::accept_drops(hook);
    });
}

/// Main thread, from Kumo's drop target.
fn on_drag(app: &AppHandle, d: Drag) {
    match d {
        Drag::Enter(pt) => {
            pebble::mood(Mood::Listening);
            pebble::look(Some(pt));
            open(app, Vec::new());
        }
        Drag::Over(pt) => pebble::look(Some(pt)),
        // The page went up over Kumo and took the drag, or the drag left: the page closes itself.
        Drag::Leave => {
            if !app
                .get_webview_window(LABEL)
                .is_some_and(|w| w.is_visible().unwrap_or(false))
            {
                rest();
            }
        }
        Drag::Drop(paths, _) => {
            *lock(&DRAGGED) = paths.clone();
            open(app, paths)
        }
    }
}

fn rest() {
    pebble::look(None);
    pebble::mood(Mood::Idle);
}

fn open(app: &AppHandle, dropped: Vec<PathBuf>) {
    let Some(win) = app.get_webview_window(LABEL) else {
        let a = app.clone();
        std::thread::spawn(move || {
            let _ = window(&a);
        });
        return;
    };
    let Some(k) = pebble::rect() else {
        return;
    };
    let (kx, ky, ks) = (k.left, k.top, (k.right - k.left) as u32);
    let scale = win.scale_factor().unwrap_or(1.0);
    let (cx, cy) = (kx + ks as i32 / 2, ky + ks as i32 / 2);
    let work = work_area_at(cx, cy);
    let r = (REACH * scale) as i32;
    let (left, top) = ((cx - r).max(work.left), (cy - r).max(work.top));
    let (right, bottom) = ((cx + r).min(work.right), (cy + r).min(work.bottom));
    let s = settings(app);
    let mid = ((work.left + work.right) / 2, (work.top + work.bottom) / 2);
    let scene = Scene {
        kumo: (
            (cx - left) as f64 / scale,
            (cy - top) as f64 / scale,
            ks as f64 / scale,
        ),
        toward: ((mid.1 - cy) as f64).atan2((mid.0 - cx) as f64),
        ring: s.pebble_drop_actions.clone(),
        own: s
            .pebble_drop_own
            .iter()
            .map(|o| OwnView {
                id: o.id.clone(),
                name: o.name.clone(),
                kind: o.kind.clone(),
            })
            .collect(),
        names: s.pebble_drop_names.clone(),
        catch: if s.pebble_drop_catch == "inhale" {
            "inhale"
        } else {
            "mist"
        },
        undo: s.pebble_drop_undo,
        dropped: dropped
            .iter()
            .map(|p| p.to_string_lossy().into_owned())
            .collect(),
    };
    *lock(&SCENE) = Some(scene.clone());
    let _ = win.set_position(PhysicalPosition::new(left, top));
    let _ = win.set_size(PhysicalSize::new(
        (right - left) as u32,
        (bottom - top) as u32,
    ));
    let _ = win.show();
    let _ = app.emit_to(LABEL, "drop://open", scene);
}

#[tauri::command]
pub fn drop_scene() -> Option<Scene> {
    lock(&SCENE).clone()
}

/// The page is done (drag left, nothing chosen, or the result was shown).
#[tauri::command]
pub fn drop_close(app: AppHandle) {
    *lock(&SCENE) = None;
    if let Some(w) = app.get_webview_window(LABEL) {
        let _ = w.hide();
    }
    rest();
}

/// Kumo's eyes follow the dragged file.
#[tauri::command]
pub fn drop_look() {
    pebble::look(Some(cursor_pos()));
}

#[tauri::command]
pub fn drop_mood(mood: String) {
    match mood.as_str() {
        "catch" => pebble::play(Gesture::Bounce),
        "think" => pebble::mood(Mood::Thinking),
        "happy" => pebble::mood(Mood::Happy),
        "oops" => pebble::mood(Mood::Oops),
        "listen" => pebble::mood(Mood::Listening),
        _ => pebble::mood(Mood::Idle),
    }
}

#[derive(Serialize)]
pub struct Item {
    path: String,
    name: String,
    kind: Kind,
    /// Why Shred, Tidy and Zip are refused here (an i18n code), if they are.
    refused: Option<&'static str>,
}

fn env_dir(k: &str) -> Option<PathBuf> {
    std::env::var_os(k)
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
}

/// Folders Kumo never shreds, tidies or zips from (with everything in them), and the person's
/// own folders, refused only as themselves.
fn guarded() -> (Vec<PathBuf>, Vec<PathBuf>) {
    let mut system: Vec<PathBuf> = [
        "SystemRoot",
        "ProgramFiles",
        "ProgramFiles(x86)",
        "ProgramData",
    ]
    .iter()
    .filter_map(|k| env_dir(k))
    .collect();
    system.extend(env_dir("APPDATA").map(|d| d.join("Teko")));
    system.extend(env_dir("LOCALAPPDATA").map(|d| d.join("Teko")));
    if let Some(dir) = std::env::current_exe()
        .ok()
        .and_then(|e| e.parent().map(Path::to_path_buf))
    {
        system.push(dir);
    }
    let mut homes = teko_win::search::user_folders();
    homes.extend(env_dir("USERPROFILE"));
    homes.extend(env_dir("OneDrive"));
    (system, homes)
}

fn item(p: &Path) -> Item {
    let (system, homes) = guarded();
    Item {
        path: p.to_string_lossy().into_owned(),
        name: p
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| p.to_string_lossy().into_owned()),
        kind: core::kind_of(p, p.is_dir()),
        refused: core::refuse(p, &system, &homes),
    }
}

#[tauri::command]
pub fn drop_info(paths: Vec<String>) -> Vec<Item> {
    paths.iter().map(|p| item(Path::new(p))).collect()
}

/// Ask Kumo: up to three picks for the first dropped item.
#[tauri::command]
pub async fn drop_picks(path: String) -> Vec<Pick> {
    tauri::async_runtime::spawn_blocking(move || {
        let p = Path::new(&path);
        let i = item(p);
        let mut out = core::picks(
            &core::Seen {
                path: p,
                kind: i.kind,
                copy_of: core::copy_of(p),
            },
            &teko_win::search::homes(),
        );
        if i.refused.is_some() {
            out.retain(|k| !matches!(k.action, "shred" | "tidy" | "zip"));
        }
        out
    })
    .await
    .unwrap_or_default()
}

#[derive(Serialize, Default)]
pub struct Outcome {
    action: String,
    count: usize,
    /// New names (Zip) or the folder things went to (Tidy).
    out: Vec<String>,
    text: Option<String>,
    /// Undo handle and its window in seconds.
    undo: Option<u64>,
    secs: u32,
}

fn new_id() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn text_of(p: &Path) -> Result<String, String> {
    let kind = core::kind_of(p, p.is_dir());
    let text = match kind {
        Kind::Img => teko_win::ocr::recognize_file(p, None).ok().map(|t| t.text),
        _ => core::text_of(p, kind),
    };
    text.filter(|t| !t.trim().is_empty())
        .ok_or_else(|| "no_text".to_string())
}

/// Puts a parked (Shred) or moved (Tidy) item back under its old name, or a free one if that
/// name is taken now. Returns where it is.
fn put_back(p: &Pending) -> std::io::Result<PathBuf> {
    let to = if p.from.exists() {
        core::unique(
            p.from.parent().unwrap_or(Path::new(".")),
            &p.from.file_name().unwrap_or_default().to_string_lossy(),
            |q| q.exists(),
        )
    } else {
        p.from.clone()
    };
    std::fs::rename(&p.to, &to)?;
    if p.shred {
        teko_win::control::set_hidden(&to, false);
    }
    Ok(to)
}

/// A Shred whose undo window ended goes to the Recycle Bin under its own name, so it can be
/// restored from there. If Windows refuses, it stays where it was: nothing is lost.
fn recycle_shred(p: &Pending) {
    match put_back(p) {
        Ok(back) => {
            if let Err(e) = teko_win::control::recycle(&[back]) {
                log(&format!("shred not recycled, file kept: {e}"));
            }
        }
        Err(e) => log(&format!("shred not restored for the Recycle Bin: {e}")),
    }
}

/// Ends an undo window: Shred goes to the Recycle Bin, Tidy just forgets.
fn finish(id: u64) {
    let done: Vec<Pending> = {
        let mut list = lock(&PENDING);
        let (done, keep) = list.drain(..).partition(|p| p.id == id);
        *list = keep;
        save_pending(&list);
        done
    };
    for p in done.iter().filter(|p| p.shred) {
        recycle_shred(p);
    }
}

fn keep_for_undo(items: Vec<Pending>, secs: u32) -> Option<u64> {
    let id = items.first()?.id;
    {
        let mut list = lock(&PENDING);
        list.extend(items);
        save_pending(&list);
    }
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(secs as u64));
        finish(id);
    });
    Some(id)
}

fn shred(paths: &[PathBuf], secs: u32) -> Result<Outcome, String> {
    if secs == 0 {
        teko_win::control::recycle(paths).map_err(|_| "failed".to_string())?;
        return Ok(Outcome {
            count: paths.len(),
            ..Default::default()
        });
    }
    let id = new_id();
    let mut parked: Vec<Pending> = Vec::new();
    for p in paths {
        let to = core::staged(p, id);
        if std::fs::rename(p, &to).is_err() {
            // One file would not move: the ones already parked come back, nothing is half done.
            for done in &parked {
                if let Err(e) = put_back(done) {
                    log(&format!("shred rollback failed: {e}"));
                }
            }
            return Err("failed".into());
        }
        teko_win::control::set_hidden(&to, true);
        parked.push(Pending {
            id,
            shred: true,
            from: p.clone(),
            to,
        });
    }
    Ok(Outcome {
        count: paths.len(),
        undo: keep_for_undo(parked, secs),
        secs,
        ..Default::default()
    })
}

fn tidy(paths: &[PathBuf], dest: Option<String>, secs: u32) -> Result<Outcome, String> {
    let id = new_id();
    let homes = teko_win::search::homes();
    let mut moved = Vec::new();
    let mut dirs = Vec::new();
    for p in paths {
        let dir = match &dest {
            Some(d) => PathBuf::from(d),
            None => core::home_for(core::kind_of(p, p.is_dir()), &homes),
        };
        if p.parent()
            .is_some_and(|parent| core::same_path(parent, &dir))
        {
            continue; // already there
        }
        let to = core::move_into(p, &dir).map_err(|e| {
            if e.to_string() == "cross-drive folder" {
                "cross_drive"
            } else {
                "failed"
            }
            .to_string()
        })?;
        let shown = dir.to_string_lossy().into_owned();
        if !dirs.contains(&shown) {
            dirs.push(shown);
        }
        moved.push(Pending {
            id,
            shred: false,
            from: p.clone(),
            to,
        });
    }
    let count = moved.len();
    Ok(Outcome {
        count,
        out: dirs,
        undo: keep_for_undo(moved, secs),
        secs,
        ..Default::default()
    })
}

/// Does `action` on the dropped `paths` (Tidy may say where with `dest`).
#[tauri::command]
pub async fn drop_run(
    app: AppHandle,
    action: String,
    paths: Vec<String>,
    dest: Option<String>,
) -> Result<Outcome, String> {
    let s = settings(&app);
    let paths: Vec<PathBuf> = paths.into_iter().map(PathBuf::from).collect();
    if paths.is_empty() || !was_dragged(&paths) {
        return Err("failed".into());
    }
    if matches!(action.as_str(), "shred" | "tidy" | "zip") {
        if let Some(why) = paths.iter().find_map(|p| item(p).refused) {
            return Err(format!("refused_{why}"));
        }
    }
    if action == core::ALWAYS {
        // Ask anything: the small chat with the files; the person says what they want
        let a = app.clone();
        return tauri::async_runtime::spawn_blocking(move || {
            let atts = crate::chat::attachments_for(&paths, true)?;
            crate::chat::ask_small(&a, &paths, String::new(), atts);
            Ok(Outcome {
                action,
                count: paths.len(),
                ..Default::default()
            })
        })
        .await
        .map_err(|_| "failed".to_string())?;
    }
    if let Some(own) = s.pebble_drop_own.iter().find(|o| o.id == action).cloned() {
        let kinds_ok = paths
            .iter()
            .all(|p| core::own_supports(&own.kind, core::kind_of(p, p.is_dir())));
        if !kinds_ok {
            return Err("failed".into());
        }
        let a = app.clone();
        return tauri::async_runtime::spawn_blocking(move || run_own(&a, &own, &paths))
            .await
            .map_err(|_| "failed".to_string())?
            .map(|mut out| {
                out.action = action;
                out
            });
    }
    let a = app.clone();
    let act = action.clone();
    let mut out = tauri::async_runtime::spawn_blocking(move || -> Result<Outcome, String> {
        match act.as_str() {
            "shred" => shred(&paths, s.pebble_drop_undo),
            "tidy" => {
                let to =
                    dest.or_else(|| Some(s.pebble_drop_tidy_to.clone()).filter(|d| !d.is_empty()));
                tidy(&paths, to, s.pebble_drop_undo.max(4))
            }
            "zip" => {
                let mut made = Vec::new();
                for p in &paths {
                    let z = core::zip(p).map_err(|_| "failed".to_string())?;
                    made.push(
                        z.file_name()
                            .unwrap_or_default()
                            .to_string_lossy()
                            .into_owned(),
                    );
                }
                Ok(Outcome {
                    count: made.len(),
                    out: made,
                    ..Default::default()
                })
            }
            "copypath" => {
                let all: Vec<String> = paths
                    .iter()
                    .map(|p| p.to_string_lossy().into_owned())
                    .collect();
                teko_win::clipboard::set_text(&all.join("\r\n"))
                    .map_err(|_| "failed".to_string())?;
                Ok(Outcome {
                    count: all.len(),
                    out: all,
                    ..Default::default()
                })
            }
            "text" | "read" => {
                let text = text_of(&paths[0])?;
                if act == "read" {
                    crate::read_aloud::narrate(&a, &text);
                }
                Ok(Outcome {
                    count: 1,
                    text: Some(text),
                    ..Default::default()
                })
            }
            _ => Err("failed".into()),
        }
    })
    .await
    .map_err(|_| "failed".to_string())??;
    out.action = action;
    Ok(out)
}

/// The person's own action: Ask AI opens the small chat with the files and the prompt; Open with
/// hands the files to the program. Errors are drop codes (no_text, too_big, no_program, failed).
fn run_own(app: &AppHandle, own: &core::Own, paths: &[PathBuf]) -> Result<Outcome, String> {
    match own.kind.as_str() {
        "ai" => {
            let atts = crate::chat::attachments_for(paths, false)?;
            crate::chat::ask_small(app, paths, own.prompt.clone(), atts);
        }
        "open" => {
            teko_win::control::open_with(&own.program, paths).map_err(|_| {
                log("drop open with: no program");
                "no_program".to_string()
            })?;
        }
        _ => return Err("failed".into()),
    }
    Ok(Outcome {
        count: paths.len(),
        ..Default::default()
    })
}

/// Undo inside the window: a Shred comes back from hiding, a Tidy moves back.
#[tauri::command]
pub fn drop_undo(id: u64) -> Result<(), String> {
    let back: Vec<Pending> = {
        let mut list = lock(&PENDING);
        let (back, keep) = list.drain(..).partition(|p| p.id == id);
        *list = keep;
        save_pending(&list);
        back
    };
    if back.is_empty() {
        return Err("too_late".into());
    }
    // Every item is tried, so one that fails never leaves the others hidden.
    let failed = back.iter().filter(|p| put_back(p).is_err()).count();
    if failed > 0 {
        log(&format!("undo: {failed} item(s) could not come back"));
        return Err("failed".into());
    }
    Ok(())
}

/// Copies text Kumo read (Extract text) to the clipboard.
#[tauri::command]
pub fn drop_copy(text: String) -> Result<(), String> {
    teko_win::clipboard::set_text(&text).map_err(|_| "failed".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_shred_that_fails_halfway_puts_back_what_it_already_hid() {
        let d = std::env::temp_dir().join(format!("teko-shred-rollback-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let ok = d.join("keep.txt");
        std::fs::write(&ok, "x").unwrap();
        let missing = d.join("not-there.txt");
        assert!(shred(&[ok.clone(), missing], 5).is_err());
        assert!(ok.exists(), "the first file is back under its own name");
        let left: Vec<_> = std::fs::read_dir(&d).unwrap().flatten().collect();
        assert_eq!(left.len(), 1, "no hidden .teko-shred- copy is left behind");
        assert!(
            lock(&PENDING).is_empty(),
            "nothing waits for an undo that can't happen"
        );
        std::fs::remove_dir_all(d).unwrap();
    }
}
