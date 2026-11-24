//! Global shortcut: tap vs hold, conflict check. Callback seam: on_tap / on_hold_start /
//! on_hold_end (all run on the main thread).

use crate::{bubble, log, pebble, State};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Manager};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutState};
use tauri_plugin_notification::NotificationExt;
use teko_core::shortcut::{Gesture, TapHold, HOLD_MS};
use teko_pebble::Mood;

static CLASSIFIER: Mutex<TapHold> = Mutex::new(TapHold::new());
/// Modifier wait (600 ms) + Ctrl+C answer (400 ms) + UIA, with room for a slow app.
const CAPTURE_TIMEOUT: Duration = Duration::from_millis(2000);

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

/// Moves the shortcut to `new`. On failure the old one stays registered and the error is plain
/// words for the settings window.
pub fn rebind(app: &AppHandle, old: &str, new: &str) -> Result<(), String> {
    if old == new {
        return Ok(());
    }
    let sc = new
        .parse::<Shortcut>()
        .map_err(|_| format!("Teko cannot read the shortcut \"{new}\"."))?;
    let gs = app.global_shortcut();
    let old_sc = old.parse::<Shortcut>().ok();
    if let Some(o) = old_sc {
        let _ = gs.unregister(o);
    }
    if let Err(e) = gs.on_shortcut(sc, |app, _, ev| on_event(app, ev.state)) {
        log(&format!("shortcut {new} not registered: {e}"));
        if let Some(o) = old_sc {
            let _ = gs.on_shortcut(o, |app, _, ev| on_event(app, ev.state));
        }
        return Err(format!(
            "{new} is used by another app. Pick another shortcut."
        ));
    }
    // A conflict at startup leaves a warning in the tooltip; the shortcut works now.
    if let Some(tray) = app.tray_by_id("teko") {
        let _ = tray.set_tooltip(Some("Teko"));
    }
    Ok(())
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

/// Tap: capture the selection off the main thread (it waits for the modifiers to be released),
/// then open the bubble beside Pebble. A tap while the bubble is open closes it.
pub fn on_tap(app: &AppHandle) {
    if bubble::is_open() {
        bubble::close(app);
        return;
    }
    let app = app.clone();
    std::thread::spawn(move || {
        let res = teko_win::capture_selection(CAPTURE_TIMEOUT);
        let a = app.clone();
        let _ = app.run_on_main_thread(move || bubble::open_from_capture(&a, res));
    });
}

/// Hold: Pebble listens at the cursor until release (M3 wires the microphone).
pub fn on_hold_start() {
    pebble::summon(Mood::Listening);
}

pub fn on_hold_end(app: &AppHandle) {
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
