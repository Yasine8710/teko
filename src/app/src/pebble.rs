//! Pebble wiring: one window owned by the main thread, docked per settings.

use crate::log;
use std::cell::RefCell;
use tauri::AppHandle;
use teko_core::dock::{beside, dock_origin, Rect};
use teko_core::life::{Gesture, TekoEvent};
use teko_core::settings::Settings;
use teko_pebble::window::{cursor_pos, dpi_scale, primary_work_area, work_area_at, PebbleWindow};
use teko_pebble::{Mascot, Mood};

const PEBBLE_DIP: f32 = 72.0;
const MARGIN_DIP: f32 = 20.0;
const GAP_DIP: f32 = 12.0;

thread_local! {
    // The HWND belongs to the main thread; setup, tray callbacks and the wndproc all run there.
    static PEBBLE: RefCell<Option<PebbleWindow>> = const { RefCell::new(None) };
}

/// Runs `f` with Pebble if it exists. A shared borrow, so the display hook may re-enter.
fn with(f: impl FnOnce(&PebbleWindow)) {
    PEBBLE.with(|c| {
        if let Some(p) = c.try_borrow().ok().as_ref().and_then(|s| s.as_ref()) {
            f(p)
        }
    })
}

/// Creates Pebble and docks it. On failure the tray still works.
pub fn init(s: &Settings) {
    match PebbleWindow::new() {
        Ok(w) => {
            PEBBLE.with(|c| *c.borrow_mut() = Some(w));
            apply(s);
        }
        Err(e) => log(&format!("pebble unavailable: {e}")),
    }
}

/// Re-renders for the current DPI, re-docks, then shows or hides. Pebble is shown only after a
/// successful paint.
pub fn apply(s: &Settings) {
    with(|p| {
        let scale = dpi_scale(p);
        let size = (PEBBLE_DIP * scale).round() as u32;
        let margin = (MARGIN_DIP * scale).round() as i32;
        let (x, y) = dock_origin(primary_work_area(), s.dock, size as i32, margin);
        // Life always has the person's choice; it only runs while Pebble is on screen.
        p.set_life(s.pebble_life.clone());
        if let Err(e) = p.set_mascot(Mascot::from_id(&s.pebble_mascot)) {
            log(&format!("pebble mascot failed: {e}"));
        }
        match p.set_dock(x, y).and_then(|_| p.set_size(size)) {
            Ok(()) if s.show_pebble => p.show(),
            Ok(()) => p.hide(),
            Err(e) => {
                log(&format!("pebble paint failed: {e}"));
                p.hide();
            }
        }
    });
}

/// Flies to just beside the cursor with `mood`, eyes on the cursor. Never takes focus.
/// Returns where Pebble lands (screen pixels), or None without Pebble.
pub fn summon(mood: Mood) -> Option<Rect> {
    let mut landed = None;
    with(|p| {
        let c = cursor_pos();
        let size = p.size() as i32;
        let gap = (GAP_DIP * dpi_scale(p)).round() as i32;
        let (x, y) = beside(c, size, gap, work_area_at(c.0, c.1));
        p.fly_to(x, y); // first: the window starts moving before any render
        p.show();
        if let Err(e) = p.set_mood(mood).and_then(|_| p.look_at(Some(c))) {
            log(&format!("pebble mood failed: {e}"));
        }
        landed = Some(Rect {
            left: x,
            top: y,
            right: x + size,
            bottom: y + size,
        });
    });
    landed
}

/// Pebble reacts to something Teko did (an answer, an error, a copy...), if the person wants it to.
pub fn react(app: &AppHandle, e: TekoEvent) {
    let _ = app.run_on_main_thread(move || with(|p| p.life_event(e)));
}

/// The Settings preview: Pebble plays one of its moves now.
#[tauri::command]
pub fn pebble_play(app: AppHandle, name: String) -> Result<(), String> {
    let g = Gesture::parse(&name).ok_or("unknown move")?;
    app.run_on_main_thread(move || with(|p| p.play(g)))
        .map_err(|e| e.to_string())
}

/// What each personality switches on, for Settings (so the page never keeps its own copy).
#[derive(serde::Serialize)]
pub struct Preset {
    personality: teko_core::life::Personality,
    behaviors: Vec<teko_core::life::Behavior>,
    energy: u8,
}

#[tauri::command]
pub fn life_presets() -> Vec<Preset> {
    use teko_core::life::Personality::*;
    [Calm, Lively, Playful, Curious, Sleepy, Showtime]
        .into_iter()
        .map(|personality| {
            let (behaviors, energy) = personality.preset();
            Preset {
                personality,
                behaviors,
                energy,
            }
        })
        .collect()
}

/// The mascots Settings offers, each as its idle picture (so the page never keeps its own art).
#[derive(serde::Serialize)]
pub struct MascotPreview {
    id: &'static str,
    svg: String,
}

#[tauri::command]
pub fn mascot_previews() -> Vec<MascotPreview> {
    Mascot::ALL
        .into_iter()
        .map(|m| MascotPreview {
            id: m.id(),
            svg: teko_pebble::mood::mood_svg(m, Mood::Idle, (0, 0), false),
        })
        .collect()
}

/// A pulse of sound waves beside Pebble (the microphone level while you hold the shortcut).
pub fn pulse() {
    with(|p| p.pulse());
}

/// Changes the mood in place.
pub fn mood(mood: Mood) {
    with(|p| {
        if let Err(e) = p.set_mood(mood) {
            log(&format!("pebble mood failed: {e}"));
        }
    });
}

/// Back to idle and the dock. Hidden Pebble (tray "Show Pebble" off) lands there unseen.
pub fn rest(show: bool) {
    with(|p| {
        if let Err(e) = p.look_at(None).and_then(|_| p.set_mood(Mood::Idle)) {
            log(&format!("pebble mood failed: {e}"));
        }
        p.dock();
        if !show {
            p.hide();
        }
    });
}
