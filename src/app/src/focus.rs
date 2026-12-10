//! Focus time (#127): a timer shown in a calm pill at the top, with a chime and a notification
//! when it ends.

use crate::log;
use std::sync::atomic::{AtomicU64, Ordering::SeqCst};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tauri::AppHandle;

const LABEL: &str = "focus";
/// The end of the focus time now running.
static UNTIL: Mutex<Option<Instant>> = Mutex::new(None);
/// Which focus time is current, so an old timer thread never ends a newer one.
static GEN: AtomicU64 = AtomicU64::new(0);

fn until() -> std::sync::MutexGuard<'static, Option<Instant>> {
    UNTIL.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn start(app: &AppHandle, minutes: u32) -> Result<String, String> {
    let end = Instant::now() + Duration::from_secs(u64::from(minutes) * 60);
    *until() = Some(end);
    let gen = GEN.fetch_add(1, SeqCst) + 1;
    log(&format!("focus: {minutes} min"));
    crate::meeting::status_pill(app, LABEL, "focus.html", "Focus time");
    let app = app.clone();
    std::thread::spawn(move || {
        while Instant::now() < end && GEN.load(SeqCst) == gen {
            std::thread::sleep(Duration::from_millis(500));
        }
        if GEN.load(SeqCst) == gen {
            finish(&app, false);
        }
    });
    Ok(teko_core::i18n::tf(
        "eng.focus.on",
        &[("minutes", &minutes.to_string())],
    ))
}

pub fn stop(app: &AppHandle) -> Result<String, String> {
    if until().is_none() {
        return Ok(teko_core::i18n::t("eng.focus.none"));
    }
    GEN.fetch_add(1, SeqCst);
    finish(app, true);
    Ok(teko_core::i18n::t("eng.focus.ended"))
}

fn finish(app: &AppHandle, early: bool) {
    *until() = None;
    crate::meeting::close_pill(app, LABEL);
    if !early {
        crate::sfx::play(app, teko_core::sfx::Sfx::AllDone);
        crate::pebble::react(app, teko_core::life::TekoEvent::Answer);
        use tauri_plugin_notification::NotificationExt;
        let _ = app
            .notification()
            .builder()
            .title("Teko")
            .body(teko_core::i18n::t("eng.focus.over"))
            .show();
    }
}

/// Seconds of focus time left, for the pill; None when none runs.
#[tauri::command]
pub fn focus_elapsed() -> Option<u64> {
    until().map(|t| t.saturating_duration_since(Instant::now()).as_secs())
}

#[tauri::command]
pub fn focus_stop(app: AppHandle) {
    let _ = stop(&app);
}
