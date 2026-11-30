//! Teko must never sit frozen: if its window thread stops answering for too long, keep a small
//! memory dump (so the cause can be found) and start a fresh copy.

use crate::log;
use std::sync::mpsc;
use std::time::{Duration, Instant};
use tauri::AppHandle;

/// Silence from the window thread this long, twice in a row, is a freeze.
const FROZEN: Duration = Duration::from_secs(12);
const TICK: Duration = Duration::from_secs(3);
/// A copy that freezes right after starting is not restarted again (no restart loop).
const MIN_UPTIME: Duration = Duration::from_secs(90);
/// A dump that takes longer is given up so the restart still happens.
const DUMP_WAIT: Duration = Duration::from_secs(20);

fn answers(app: &AppHandle, within: Duration) -> Option<bool> {
    let (tx, rx) = mpsc::channel();
    app.run_on_main_thread(move || {
        let _ = tx.send(());
    })
    .ok()?;
    Some(rx.recv_timeout(within).is_ok())
}

pub fn start(app: AppHandle) {
    let started = Instant::now();
    let _ = std::thread::Builder::new()
        .name("watchdog".into())
        .spawn(move || loop {
            std::thread::sleep(TICK);
            match answers(&app, FROZEN) {
                None => return, // the app is shutting down
                Some(true) => continue,
                Some(false) => {}
            }
            // Slow once is not frozen: a second ping must also go unanswered.
            if answers(&app, FROZEN) != Some(false) {
                continue;
            }
            let dump = teko_core::settings::default_path().with_file_name("hang.dmp");
            let written = std::env::current_exe()
                .map_err(|e| e.to_string())
                .and_then(|exe| teko_win::hang::dump_via_helper(&exe, &dump, DUMP_WAIT));
            log(&format!(
                "window thread frozen for {} s: dump {:?}",
                FROZEN.as_secs() * 2,
                written.map(|_| dump.display().to_string())
            ));
            if started.elapsed() < MIN_UPTIME {
                log("frozen soon after start: not restarting");
                return;
            }
            match std::env::current_exe()
                .map_err(|e| e.to_string())
                .and_then(|exe| teko_win::hang::relaunch_in(&exe, 2))
            {
                Ok(()) => std::process::exit(3),
                Err(e) => {
                    log(&format!("restart after freeze failed: {e}"));
                    return;
                }
            }
        });
}
