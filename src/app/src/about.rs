//! Settings > About and History helpers: the version, the tutorial replay, and opening a chat
//! thread from the list. The replay is the first-run window; it practises on sample text and never
//! reads or pastes into another app.

use tauri::AppHandle;

#[tauri::command]
pub fn about_version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

#[tauri::command]
pub fn replay_tutorial(app: AppHandle) {
    crate::lock::off_callback(move || crate::onboarding::open(&app));
}

#[tauri::command]
pub fn open_chat_thread(app: AppHandle, id: i64) {
    crate::lock::off_callback(move || {
        crate::chat::open_thread(&app, id);
        crate::chat::open_window(&app);
    });
}
