//! Opt-in crash reports. A panic hook writes a text report to `%APPDATA%\Teko\crashes` while the
//! setting is on; the next start shows it and asks. Nothing is sent: "Send" only opens a
//! pre-filled GitHub issue page in the browser, which the person submits themselves.

use crate::log;
use std::sync::atomic::{AtomicBool, Ordering};
use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindowBuilder};
use teko_core::crash::{self, Report};
use teko_core::settings;

const LABEL: &str = "crash";
/// Public, releases-only repo (the source repo is private). Created with #23.
pub(crate) const ISSUE_REPO: &str = "Yasine8710/teko-releases";

static ENABLED: AtomicBool = AtomicBool::new(false);

pub fn set_enabled(on: bool) {
    ENABLED.store(on, Ordering::Relaxed);
}

fn dir() -> std::path::PathBuf {
    settings::default_path().with_file_name("crashes")
}

fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

fn home() -> Option<String> {
    std::env::var("USERPROFILE").ok()
}

fn report_from(info: &std::panic::PanicHookInfo) -> Report {
    let message = info
        .payload()
        .downcast_ref::<&str>()
        .map(|s| s.to_string())
        .or_else(|| info.payload().downcast_ref::<String>().cloned())
        .unwrap_or_else(|| "(no message)".into());
    let location = info.location().map_or_else(
        || "(unknown)".into(),
        |l| format!("{}:{}", l.file(), l.line()),
    );
    Report {
        version: env!("CARGO_PKG_VERSION").into(),
        os: format!("{} {}", std::env::consts::OS, std::env::consts::ARCH),
        message,
        location,
        backtrace: std::backtrace::Backtrace::force_capture().to_string(),
        when: now(),
    }
}

/// Installs the hook once, before anything can panic. It always calls the previous hook too.
pub fn install_hook() {
    let prev = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        if ENABLED.load(Ordering::Relaxed) {
            // Nothing in here may panic again.
            let report = report_from(info);
            let text = crash::format_report(&report, home().as_deref());
            let _ = crash::save(&dir(), report.when, &text);
        }
        prev(info);
    }));
}

/// At start: if a report is waiting and the setting is on, ask what to do with it.
pub fn offer_if_pending(app: &AppHandle) {
    if !ENABLED.load(Ordering::Relaxed) || crash::newest(&dir()).is_none() {
        return;
    }
    if app.get_webview_window(LABEL).is_some() {
        return;
    }
    // Same app data dir as every other window: one WebView2 environment (Orbit lesson 6).
    let built = crate::lock::locked(WebviewWindowBuilder::new(
        app,
        LABEL,
        WebviewUrl::App("crash.html".into()),
    ))
    .title("Teko closed unexpectedly")
    .inner_size(560.0, 520.0)
    .resizable(false)
    .maximizable(false)
    .center()
    .build();
    if let Err(e) = built {
        log(&format!("crash window failed: {e}"));
    }
}

/// The waiting report's text, exactly what "Send" would put in the issue.
#[tauri::command]
pub fn crash_pending() -> Option<String> {
    crash::newest(&dir())
}

/// Opens the pre-filled issue page, then deletes the reports. The person still has to press
/// Submit on GitHub.
#[tauri::command]
pub fn crash_send(app: AppHandle) -> Result<(), String> {
    let text = crash::newest(&dir()).ok_or("There is no crash report.")?;
    let url = crash::issue_url(ISSUE_REPO, "Crash report", &text);
    // rundll32 takes the link as one argument; `cmd /c start` would split it at every "&".
    std::process::Command::new("rundll32")
        .args(["url.dll,FileProtocolHandler", &url])
        .spawn()
        .map_err(|e| {
            log(&format!("open crash issue failed: {e}"));
            "Windows could not open your browser.".to_string()
        })?;
    crash::clear(&dir());
    close(&app);
    Ok(())
}

#[tauri::command]
pub fn crash_discard(app: AppHandle) {
    crash::clear(&dir());
    close(&app);
}

fn close(app: &AppHandle) {
    if let Some(w) = app.get_webview_window(LABEL) {
        let _ = w.close();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_real_panic_becomes_a_report_with_message_and_place() {
        use std::sync::Mutex;
        static GOT: Mutex<Option<Report>> = Mutex::new(None);
        let prev = std::panic::take_hook();
        std::panic::set_hook(Box::new(|info| {
            *GOT.lock().unwrap() = Some(report_from(info));
        }));
        let _ = std::panic::catch_unwind(|| panic!("boom {}", 42));
        let _ = std::panic::catch_unwind(|| {
            let v: Vec<u8> = Vec::new();
            v[3]
        });
        std::panic::set_hook(prev);
        let r = GOT.lock().unwrap().take().expect("hook ran");
        assert!(r.message.contains("index out of bounds"), "{}", r.message);
        assert!(r.location.contains("crash.rs"), "{}", r.location);
        assert_eq!(r.version, env!("CARGO_PKG_VERSION"));
        assert!(r.os.starts_with("windows"));
        assert!(!r.backtrace.is_empty() && r.when > 1_600_000_000);
    }

    #[test]
    fn enabling_is_a_plain_switch() {
        set_enabled(true);
        assert!(ENABLED.load(Ordering::Relaxed));
        set_enabled(false);
        assert!(!ENABLED.load(Ordering::Relaxed));
    }

    #[test]
    fn the_report_folder_sits_next_to_the_settings() {
        assert_eq!(dir().file_name().unwrap(), "crashes");
        assert_eq!(dir().parent(), settings::default_path().parent());
    }
}
