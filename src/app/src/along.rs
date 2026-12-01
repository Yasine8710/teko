//! The small card beside Kumo: while Teko reads a selection aloud, the text with a tiny mascot
//! hopping onto each word as it is spoken; while the person dictates, the words not typed yet.
//! It never takes focus and lets clicks through, so the person's app keeps working.

use crate::log;
use serde::Serialize;
use std::sync::Mutex;
use tauri::{
    AppHandle, Emitter, Manager, PhysicalPosition, PhysicalSize, WebviewUrl, WebviewWindow,
    WebviewWindowBuilder,
};
use teko_core::dock::Rect;
use teko_pebble::window::{cursor_pos, work_area_at};

const LABEL: &str = "along";
/// CSS pixels.
const READ: (f64, f64) = (400.0, 236.0);
const DICTATE: (f64, f64) = (380.0, 132.0);
const GAP: f64 = 10.0;

/// Everything the page shows; the page asks for it when it loads (events sent earlier are lost).
#[derive(Clone, Default, Serialize)]
pub struct Card {
    /// "read", "dictate" or "" (hidden).
    mode: &'static str,
    words: Vec<String>,
    word: Option<usize>,
    typed: String,
    waiting: String,
    /// A notice code for dictation ("keys": let go of the shortcut keys to type).
    note: &'static str,
    mascot: String,
}

static CARD: Mutex<Option<Card>> = Mutex::new(None);

fn card() -> std::sync::MutexGuard<'static, Option<Card>> {
    CARD.lock().unwrap_or_else(|e| e.into_inner())
}

#[tauri::command]
pub fn along_state() -> Card {
    card().clone().unwrap_or_default()
}

fn window(app: &AppHandle) -> tauri::Result<WebviewWindow> {
    if let Some(w) = app.get_webview_window(LABEL) {
        return Ok(w);
    }
    crate::lock::locked(WebviewWindowBuilder::new(
        app,
        LABEL,
        WebviewUrl::App("along.html".into()),
    ))
    .title("Teko card")
    .transparent(true)
    .decorations(false)
    .always_on_top(true)
    .skip_taskbar(true)
    .shadow(false)
    .resizable(false)
    .visible(false)
    .focusable(false)
    .inner_size(READ.0, READ.1)
    .build()
}

fn mascot(app: &AppHandle) -> String {
    let id = app
        .state::<crate::State>()
        .0
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .pebble_mascot
        .clone();
    teko_pebble::mood::mood_svg(
        teko_pebble::Mascot::from_id(&id),
        teko_pebble::Mood::Happy,
        (0, 0),
        false,
    )
}

/// Sizes the card and puts it beside Kumo (or the cursor without Kumo), then shows it.
/// Call from a worker thread: building a window on the main thread can hang Teko.
fn show(app: &AppHandle, kumo: Option<Rect>, size: (f64, f64)) {
    let win = match window(app) {
        Ok(w) => w,
        Err(e) => return log(&format!("card window failed: {e}")),
    };
    let scale = win.scale_factor().unwrap_or(1.0);
    let px = |v: f64| (v * scale).round() as i32;
    let anchor = kumo.unwrap_or_else(|| {
        let c = cursor_pos();
        Rect {
            left: c.0,
            top: c.1 + px(24.0),
            right: c.0,
            bottom: c.1 + px(24.0),
        }
    });
    let work = work_area_at(
        (anchor.left + anchor.right) / 2,
        (anchor.top + anchor.bottom) / 2,
    );
    let (w, h) = (px(size.0), px(size.1));
    let (x, y) = teko_core::along::card_beside(anchor, (w, h), px(GAP), work);
    let _ = win.set_size(PhysicalSize::new(w as u32, h as u32));
    let _ = win.set_position(PhysicalPosition::new(x, y));
    let _ = win.set_ignore_cursor_events(true);
    let _ = win.show();
}

fn send(app: &AppHandle) {
    let c = card().clone().unwrap_or_default();
    let _ = app.emit_to(LABEL, "along://state", c);
}

/// Reading starts: the card shows `words` beside Kumo.
pub fn read(app: &AppHandle, kumo: Option<Rect>, words: Vec<String>) {
    *card() = Some(Card {
        mode: "read",
        words,
        mascot: mascot(app),
        ..Card::default()
    });
    show(app, kumo, READ);
    send(app);
}

/// The voice reached word `i`. False while no reading card exists yet (send it again later).
pub fn word(app: &AppHandle, i: usize) -> bool {
    if let Some(c) = card().as_mut().filter(|c| c.mode == "read") {
        c.word = Some(i);
    } else {
        return false;
    }
    let _ = app.emit_to(LABEL, "along://word", i);
    true
}

/// Dictation starts: an empty card beside Kumo.
pub fn dictate(app: &AppHandle, kumo: Option<Rect>) {
    *card() = Some(Card {
        mode: "dictate",
        mascot: mascot(app),
        ..Card::default()
    });
    show(app, kumo, DICTATE);
    send(app);
}

/// New dictation state: the end of what was typed and the words still waiting.
pub fn dictated(app: &AppHandle, typed: &str, waiting: &str) {
    if let Some(c) = card().as_mut().filter(|c| c.mode == "dictate") {
        // The card only has room for the last few typed words.
        let tail: Vec<&str> = typed.split_whitespace().rev().take(8).collect();
        c.typed = tail.into_iter().rev().collect::<Vec<_>>().join(" ");
        c.waiting = waiting.to_string();
    } else {
        return;
    }
    send(app);
}

/// A notice on the dictation card ("" clears it): keys, moved, password or checking.
pub fn note(app: &AppHandle, code: &'static str) {
    if let Some(c) = card().as_mut().filter(|c| c.mode == "dictate") {
        c.note = code;
    } else {
        return;
    }
    send(app);
}

/// True when the dictation card shows a problem the person should read (not "checking").
pub fn has_note() -> bool {
    card()
        .as_ref()
        .is_some_and(|c| !c.note.is_empty() && c.note != "checking")
}

/// Hides the card if it is showing `mode` (a newer reading or dictation keeps it).
pub fn hide(app: &AppHandle, mode: &str) {
    {
        let mut c = card();
        if !c.as_ref().is_some_and(|c| c.mode == mode) {
            return;
        }
        *c = None;
    }
    send(app);
    if let Some(w) = app.get_webview_window(LABEL) {
        let _ = w.hide();
    }
}
