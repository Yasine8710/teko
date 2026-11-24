//! Sound effects for what the person does with Pebble: reads the settings, then plays.
use crate::State;
use tauri::{AppHandle, Manager};
use teko_core::sfx::{gain, Sfx};

/// Plays `s` unless sound effects are off.
pub fn play(app: &AppHandle, s: Sfx) {
    let Some(state) = app.try_state::<State>() else {
        return;
    };
    let (on, volume) = {
        let g = state.0.lock().unwrap_or_else(|e| e.into_inner());
        (g.sfx_enabled, g.sfx_volume)
    };
    if on {
        teko_win::sfx::play(s, gain(volume));
    }
}

/// A page asks for one of the named sounds (the menu, the answer card).
#[tauri::command]
pub fn sfx(app: AppHandle, name: String) -> Result<(), String> {
    let s = Sfx::parse(&name).ok_or("unknown sound")?;
    play(&app, s);
    Ok(())
}

/// The Settings test button: plays at the slider's volume even while the switch is still off.
#[tauri::command]
pub fn sfx_preview(volume: u32) {
    teko_win::sfx::play(Sfx::Answer, gain(volume));
}
