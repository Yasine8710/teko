//! The settings window: a normal framed window, created on first use and then reused.

use crate::log;
use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindowBuilder};

const LABEL: &str = "settings";

pub fn open(app: &AppHandle) {
    if let Some(w) = app.get_webview_window(LABEL) {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
        return;
    }
    // Same app data dir as every other window: one WebView2 environment (Orbit lesson 6).
    let built = crate::lock::locked(WebviewWindowBuilder::new(
        app,
        LABEL,
        WebviewUrl::App("settings.html".into()),
    ))
    .title("Teko settings")
    .inner_size(840.0, 620.0)
    .min_inner_size(720.0, 520.0)
    .center()
    .build();
    if let Err(e) = built {
        log(&format!("settings window failed: {e}"));
    }
}
