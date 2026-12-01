//! "What's new" (#79): on the first start after a new version, one short card with the changes.
//! The text lives in `i18n/*.json` (`whatsnew.item1`...), rewritten with each release.

use crate::log;
use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindowBuilder};

const LABEL: &str = "whatsnew";

pub fn open(app: &AppHandle) {
    if let Some(w) = app.get_webview_window(LABEL) {
        let _ = w.set_focus();
        return;
    }
    let built = crate::lock::locked(WebviewWindowBuilder::new(
        app,
        LABEL,
        WebviewUrl::App("whatsnew.html".into()),
    ))
    .title("Teko")
    .inner_size(440.0, 470.0)
    .resizable(false)
    .maximizable(false)
    .minimizable(false)
    .center()
    .build();
    if let Err(e) = built {
        log(&format!("whatsnew window failed: {e}"));
    }
}

#[tauri::command]
pub fn whatsnew_version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

#[tauri::command]
pub fn whatsnew_close(app: AppHandle) {
    if let Some(w) = app.get_webview_window(LABEL) {
        let _ = w.close();
    }
}
