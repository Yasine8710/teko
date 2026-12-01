//! Settings > About and History helpers: the version, the tutorial replay, and opening a chat
//! thread from the list. The replay is the first-run window; it practises on sample text and never
//! reads or pastes into another app.

use tauri::AppHandle;

#[tauri::command]
pub fn about_version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

/// "Send feedback" (#80): opens a pre-filled GitHub issue in the browser. Nothing is sent: the
/// person reads and edits everything, then presses Submit on GitHub.
#[tauri::command]
pub fn feedback_send() -> Result<(), String> {
    use teko_core::crash;
    let log =
        std::fs::read_to_string(teko_core::settings::default_path().with_file_name("teko.log"))
            .unwrap_or_default();
    let body = crash::feedback_report(
        env!("CARGO_PKG_VERSION"),
        &windows_version(),
        &log,
        std::env::var("USERPROFILE").ok().as_deref(),
    );
    let url = crash::issue_url(crate::crash::ISSUE_REPO, "Feedback", &body);
    // rundll32 takes the link as one argument; `cmd /c start` would split it at every "&".
    std::process::Command::new("rundll32")
        .args(["url.dll,FileProtocolHandler", &url])
        .spawn()
        .map(|_| ())
        .map_err(|e| {
            crate::log(&format!("open feedback issue failed: {e}"));
            "Windows could not open your browser.".to_string()
        })
}

/// "Microsoft Windows [Version 10.0.26200.1234]" from `ver`, or a plain fallback.
fn windows_version() -> String {
    use std::os::windows::process::CommandExt as _;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    std::process::Command::new("cmd")
        .args(["/c", "ver"])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .ok()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| "Windows".into())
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
