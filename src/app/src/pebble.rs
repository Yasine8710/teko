//! Pebble wiring: one window owned by the main thread, docked per settings.

use crate::log;
use std::cell::RefCell;
use teko_core::dock::dock_origin;
use teko_core::settings::Settings;
use teko_pebble::window::{dpi_scale, primary_work_area, PebbleWindow};

const PEBBLE_DIP: f32 = 72.0;
const MARGIN_DIP: f32 = 20.0;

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
        match p.set_dock(x, y).and_then(|_| p.set_size(size)) {
            Ok(()) if s.show_pebble => {
                p.show();
                p.set_idle_gestures(true);
            }
            Ok(()) => {
                p.hide();
                p.set_idle_gestures(false);
            }
            Err(e) => {
                log(&format!("pebble paint failed: {e}"));
                p.hide();
                p.set_idle_gestures(false);
            }
        }
    });
}
