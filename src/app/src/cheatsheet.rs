//! The shortcut cheat sheet (#76): hold Ctrl+Alt alone for about a second and every Teko
//! shortcut shows beside Kumo; let go and it hides. The window never takes focus and lets clicks
//! through, so the app in front keeps the keyboard. The keys are read with GetAsyncKeyState every
//! 80 ms (two calls while Ctrl+Alt are up): no keyboard hook.

use std::time::{Duration, Instant};

use serde::Serialize;
use tauri::{
    AppHandle, Emitter, Manager, PhysicalPosition, PhysicalSize, WebviewUrl, WebviewWindow,
    WebviewWindowBuilder,
};
use teko_core::cheatsheet::{self, Change, Hold};
use teko_core::dock::Rect;
use teko_pebble::window::{cursor_pos, work_area_at};

use crate::{log, State};

const LABEL: &str = "sheet";
/// CSS pixels.
const SIZE: (f64, f64) = (300.0, 350.0);
const GAP: f64 = 10.0;
const POLL: Duration = Duration::from_millis(80);

#[derive(Clone, Serialize)]
pub struct Row {
    id: &'static str,
    keys: String,
}

/// The rows for the person's current shortcuts.
#[tauri::command]
pub fn sheet_rows(app: AppHandle) -> Vec<Row> {
    let s = app
        .state::<State>()
        .0
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone();
    cheatsheet::rows(&s)
        .into_iter()
        .map(|(id, keys)| Row { id, keys })
        .collect()
}

pub fn start(app: &AppHandle) {
    let app = app.clone();
    std::thread::spawn(move || {
        let t0 = Instant::now();
        let mut hold = Hold::default();
        loop {
            std::thread::sleep(POLL);
            let (ctrl_alt, other) = teko_win::input::ctrl_alt_state();
            match hold.sample(t0.elapsed().as_millis() as u64, ctrl_alt, other) {
                Some(Change::Show) => {
                    // Kumo lives on the main thread; the window is built here, off it.
                    let (tx, rx) = std::sync::mpsc::channel();
                    let _ = app.run_on_main_thread(move || {
                        let _ = tx.send(crate::pebble::rect());
                    });
                    let kumo = rx.recv_timeout(Duration::from_millis(300)).ok().flatten();
                    show(&app, kumo);
                }
                Some(Change::Hide) => {
                    if let Some(w) = app.get_webview_window(LABEL) {
                        let _ = w.hide();
                    }
                }
                None => {}
            }
        }
    });
}

fn window(app: &AppHandle) -> tauri::Result<WebviewWindow> {
    if let Some(w) = app.get_webview_window(LABEL) {
        return Ok(w);
    }
    crate::lock::locked(WebviewWindowBuilder::new(
        app,
        LABEL,
        WebviewUrl::App("sheet.html".into()),
    ))
    .title("Teko shortcuts")
    .transparent(true)
    .decorations(false)
    .always_on_top(true)
    .skip_taskbar(true)
    .shadow(false)
    .resizable(false)
    .visible(false)
    .focusable(false)
    .inner_size(SIZE.0, SIZE.1)
    .build()
}

fn show(app: &AppHandle, kumo: Option<Rect>) {
    let win = match window(app) {
        Ok(w) => w,
        Err(e) => return log(&format!("sheet window failed: {e}")),
    };
    let scale = win.scale_factor().unwrap_or(1.0);
    let px = |v: f64| (v * scale).round() as i32;
    let anchor = kumo.unwrap_or_else(|| {
        let c = cursor_pos();
        Rect {
            left: c.0,
            top: c.1,
            right: c.0,
            bottom: c.1,
        }
    });
    let work = work_area_at(
        (anchor.left + anchor.right) / 2,
        (anchor.top + anchor.bottom) / 2,
    );
    let (w, h) = (px(SIZE.0), px(SIZE.1));
    let (x, y) = teko_core::along::card_beside(anchor, (w, h), px(GAP), work);
    let _ = win.set_size(PhysicalSize::new(w as u32, h as u32));
    let _ = win.set_position(PhysicalPosition::new(x, y));
    let _ = win.set_ignore_cursor_events(true);
    let _ = app.emit_to(LABEL, "sheet://show", ());
    let _ = win.show();
}
