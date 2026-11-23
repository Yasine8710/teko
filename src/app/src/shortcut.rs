//! Global shortcut: tap vs hold, conflict check. Callback seam: on_tap / on_hold_start /
//! on_hold_end (all run on the main thread).

use crate::{log, pebble, State};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Manager};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutState};
use tauri_plugin_notification::NotificationExt;
use teko_core::shortcut::{Gesture, TapHold, HOLD_MS};
use teko_pebble::Mood;

static CLASSIFIER: Mutex<TapHold> = Mutex::new(TapHold::new());
/// Bumped by every summon so a stale "dock after 1.5 s" does not cut a newer one short.
static SUMMON: AtomicU64 = AtomicU64::new(0);
const THINK_MS: u64 = 1500;

fn now_ms() -> u64 {
    static EPOCH: OnceLock<Instant> = OnceLock::new();
    EPOCH.get_or_init(Instant::now).elapsed().as_millis() as u64
}

fn classifier() -> std::sync::MutexGuard<'static, TapHold> {
    CLASSIFIER.lock().unwrap_or_else(|e| e.into_inner())
}

/// Registers `accel`. On failure: log, a plain-words notification and a tray tooltip.
pub fn init(app: &AppHandle, accel: &str) {
    let res = accel
        .parse::<Shortcut>()
        .map_err(|e| (e.to_string(), false))
        .and_then(|sc| {
            app.global_shortcut()
                .on_shortcut(sc, |app, _, ev| on_event(app, ev.state))
                .map_err(|e| (e.to_string(), true))
        });
    if let Err((e, taken)) = res {
        log(&format!("shortcut {accel} not registered: {e}"));
        let msg = if taken {
            format!("{accel} is used by another app. Pick another shortcut in Settings.")
        } else {
            format!("Teko cannot read the shortcut \"{accel}\". Pick another shortcut in Settings.")
        };
        if let Err(e) = app.notification().builder().title("Teko").body(&msg).show() {
            log(&format!("notification failed: {e}"));
        }
        if let Some(tray) = app.tray_by_id("teko") {
            let _ = tray.set_tooltip(Some(&format!("Teko: {msg}")));
        }
    }
}

/// Runs on the hotkey thread (Pressed) or the plugin's release poller (Released), so the time
/// is taken here and the work is sent to the main thread.
fn on_event(app: &AppHandle, state: ShortcutState) {
    let now = now_ms();
    let gestures = match state {
        ShortcutState::Pressed => {
            classifier().press(now);
            let app = app.clone();
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(HOLD_MS));
                let g = classifier().tick(now_ms());
                dispatch(&app, g.into_iter().collect());
            });
            vec![]
        }
        ShortcutState::Released => classifier().release(now),
    };
    dispatch(app, gestures);
}

fn dispatch(app: &AppHandle, gestures: Vec<Gesture>) {
    for g in gestures {
        let a = app.clone();
        let _ = app.run_on_main_thread(move || match g {
            Gesture::Tap => on_tap(&a),
            Gesture::HoldStart => on_hold_start(),
            Gesture::HoldEnd => on_hold_end(&a),
        });
    }
}

fn show_pebble(app: &AppHandle) -> bool {
    app.try_state::<State>()
        .is_none_or(|s| s.0.lock().unwrap_or_else(|e| e.into_inner()).show_pebble)
}

/// Tap: Pebble flies to the cursor thinking, then docks after 1.5 s.
// shortcut: no selection capture or bubble yet (#7+); the tap only summons Pebble.
pub fn on_tap(app: &AppHandle) {
    let id = SUMMON.fetch_add(1, Ordering::SeqCst) + 1;
    pebble::summon(Mood::Thinking);
    let app = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(THINK_MS));
        let a = app.clone();
        let _ = app.run_on_main_thread(move || {
            if SUMMON.load(Ordering::SeqCst) == id {
                pebble::rest(show_pebble(&a));
            }
        });
    });
}

/// Hold: Pebble listens at the cursor until release (M3 wires the microphone).
pub fn on_hold_start() {
    SUMMON.fetch_add(1, Ordering::SeqCst);
    pebble::summon(Mood::Listening);
}

pub fn on_hold_end(app: &AppHandle) {
    SUMMON.fetch_add(1, Ordering::SeqCst);
    pebble::rest(show_pebble(app));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_shortcut_parses() {
        assert!(teko_core::shortcut::DEFAULT.parse::<Shortcut>().is_ok());
        assert!("Ctrl+Shift+Nope".parse::<Shortcut>().is_err());
    }
}
