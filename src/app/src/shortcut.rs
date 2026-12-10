//! Global shortcut: tap vs hold, conflict check. Callback seam: on_tap / on_hold_start /
//! on_hold_end (all run on the main thread).

use crate::{bubble, log, State};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Manager};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutState};
use tauri_plugin_notification::NotificationExt;
use teko_core::shortcut::{accelerator, conflict_notice, Gesture, Slot, TapHold, HOLD_MS, SLOTS};

static CLASSIFIER: Mutex<TapHold> = Mutex::new(TapHold::new());
/// Modifier wait (up to 2.5 s) + Ctrl+C answer (400 ms) + UIA, with room for a slow app.
const CAPTURE_TIMEOUT: Duration = Duration::from_millis(4000);

fn now_ms() -> u64 {
    static EPOCH: OnceLock<Instant> = OnceLock::new();
    EPOCH.get_or_init(Instant::now).elapsed().as_millis() as u64
}

fn classifier() -> std::sync::MutexGuard<'static, TapHold> {
    CLASSIFIER.lock().unwrap_or_else(|e| e.into_inner())
}

fn parsed(value: &str, slot: Slot) -> Result<Shortcut, String> {
    accelerator(value, slot)?
        .parse::<Shortcut>()
        .map_err(|_| format!("Teko cannot read the shortcut \"{value}\"."))
}

fn register(app: &AppHandle, slot: Slot, key: Shortcut) -> Result<(), String> {
    app.global_shortcut()
        .on_shortcut(key, move |app, _, ev| {
            if slot == Slot::Main {
                on_event(app, ev.state);
            } else if slot == Slot::Dictate {
                // Hold to talk: the words are typed when the keys are let go.
                match ev.state {
                    ShortcutState::Pressed => crate::dictate::press(app),
                    ShortcutState::Released => crate::dictate::release(app),
                }
            } else if ev.state == ShortcutState::Pressed {
                let a = app.clone();
                let _ = app.run_on_main_thread(move || match slot {
                    Slot::Chat => crate::chat::toggle_window(&a),
                    Slot::Speak => crate::read_aloud::selection(&a, false),
                    Slot::Translate => crate::read_aloud::selection(&a, true),
                    Slot::Command => crate::agent::toggle(&a),
                    Slot::Find => crate::finder::toggle(&a),
                    Slot::Download => crate::brook::toggle_entry(&a),
                    Slot::Main | Slot::Dictate => {}
                });
            }
        })
        .map_err(|e| {
            log(&format!("shortcut registration failed: {e}"));
            "That shortcut is used by another app. Pick another shortcut.".into()
        })
}

/// Registers only the shortcuts whose feature is on. A conflict leaves the others working, and
/// all conflicts share one notification.
pub fn init(app: &AppHandle, settings: &teko_core::settings::Settings) {
    let mut failed = Vec::new();
    for (slot, value) in settings.active_shortcuts() {
        match parsed(value, slot).and_then(|key| register(app, slot, key)) {
            Ok(()) => log(&format!("shortcut registered: {slot:?}")),
            Err(msg) => {
                log(&format!("{value}: {msg}"));
                failed.push(value);
            }
        }
    }
    if let Some(msg) = conflict_notice(&failed) {
        let _ = app.notification().builder().title("Teko").body(&msg).show();
        if let Some(tray) = app.tray_by_id("teko") {
            let _ = tray.set_tooltip(Some(&format!("Teko: {msg}")));
        }
    }
}

/// A conflict at startup leaves a warning in the tray tooltip; call this once shortcuts work.
pub fn clear_conflict_notice(app: &AppHandle) {
    if let Some(tray) = app.tray_by_id("teko") {
        let _ = tray.set_tooltip(Some("Teko"));
    }
}

/// Register first: a rejected replacement never releases the working shortcut.
pub fn rebind(app: &AppHandle, slot: Slot, old: &str, new: &str) -> Result<(), String> {
    let new_key = parsed(new, slot)?;
    let old_key = parsed(old, slot).ok();
    if old_key == Some(new_key) && app.global_shortcut().is_registered(new_key) {
        return Ok(());
    }
    register(app, slot, new_key)?;
    if let Some(old_key) =
        old_key.filter(|key| *key != new_key && app.global_shortcut().is_registered(*key))
    {
        if let Err(e) = app.global_shortcut().unregister(old_key) {
            let _ = app.global_shortcut().unregister(new_key);
            log(&format!("shortcut release failed: {e}"));
            return Err("Windows could not change that shortcut. Try again.".into());
        }
    }
    Ok(())
}

/// Moves one slot from `before` to `after`; None is a slot Teko does not hold (its feature is off).
fn apply(
    app: &AppHandle,
    slot: Slot,
    before: Option<&str>,
    after: Option<&str>,
) -> Result<(), String> {
    match (before, after) {
        (Some(old), Some(new)) => rebind(app, slot, old, new),
        (None, Some(new)) => {
            let key = parsed(new, slot)?;
            if app.global_shortcut().is_registered(key) {
                return Ok(());
            }
            register(app, slot, key)
        }
        (Some(old), None) => match parsed(old, slot) {
            Ok(key) if app.global_shortcut().is_registered(key) => {
                app.global_shortcut().unregister(key).map_err(|e| {
                    log(&format!("shortcut release failed: {e}"));
                    "Windows could not change that shortcut. Try again.".to_string()
                })
            }
            _ => Ok(()),
        },
        (None, None) => Ok(()),
    }
}

pub fn rebind_all(
    app: &AppHandle,
    old: &teko_core::settings::Settings,
    new: &teko_core::settings::Settings,
) -> Result<(), String> {
    let mut changed = Vec::new();
    for ((slot, before), after) in SLOTS.into_iter().zip(old.shortcuts()).zip(new.shortcuts()) {
        let before = old.slot_on(slot).then_some(before);
        let after = new.slot_on(slot).then_some(after);
        if before == after {
            continue;
        }
        // A slot that never registered (a conflict at start) has nothing to restore.
        let held = before
            .filter(|b| parsed(b, slot).is_ok_and(|key| app.global_shortcut().is_registered(key)));
        if let Err(e) = apply(app, slot, before, after) {
            for (slot, held, after) in changed.into_iter().rev() {
                if let Err(rollback) = apply(app, slot, after, held) {
                    log(&rollback);
                }
            }
            return Err(e);
        }
        changed.push((slot, held, after));
    }
    Ok(())
}

/// Runs on the hotkey thread (Pressed) or the plugin's release poller (Released), so the time
/// is taken here and the work is sent to the main thread.
fn on_event(app: &AppHandle, state: ShortcutState) {
    let now = now_ms();
    let gestures = match state {
        ShortcutState::Pressed => {
            crate::pebble::wake(app);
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
            Gesture::HoldStart => on_hold_start(&a),
            Gesture::HoldEnd => on_hold_end(&a),
            Gesture::HoldCancel => crate::voice::hold_cancel(),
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
pub fn on_hold_start(app: &AppHandle) {
    crate::voice::hold_start(app);
}

pub fn on_hold_end(app: &AppHandle) {
    crate::voice::hold_end(app, show_pebble(app));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn canonical_shortcuts_parse_for_windows() {
        for value in [
            "Ctrl+Shift+Space",
            "Alt+Q",
            "Ctrl+Alt+R",
            "Ctrl+Alt+T",
            "Win+Home",
            "Ctrl+ArrowUp",
            "Alt+Comma",
            "Ctrl+F24",
        ] {
            assert!(parsed(value, Slot::Main).is_ok(), "{value}");
        }
        assert!(parsed("F8", Slot::Chat).is_ok());
    }

    #[test]
    fn default_shortcut_parses() {
        assert!(teko_core::shortcut::DEFAULT.parse::<Shortcut>().is_ok());
        assert!("Ctrl+Shift+Nope".parse::<Shortcut>().is_err());
    }
}
