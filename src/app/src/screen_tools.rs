//! Screen tools: drag an area on any monitor, read its text with Windows OCR, then ask about the
//! text, or (only when the person asks) about the picture itself.
//!
//! One transparent picker window covers each monitor, so every page measures in its own
//! monitor's pixels and mixed DPI just works. Nothing leaves the PC here: the picture goes to the
//! AI provider only when "Ask about the picture" is pressed in the bubble.

use crate::chat::base64;
use crate::{bubble, log, pebble, State};
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::Duration;
use tauri::{
    AppHandle, Manager, PhysicalPosition, PhysicalSize, WebviewUrl, WebviewWindow,
    WebviewWindowBuilder,
};
use teko_core::region::{self, Dragged, Monitor};
use teko_pebble::Mood;
use teko_win::{ocr, screen};

const PREFIX: &str = "region-";
/// The window must be gone from the screen before the picture is taken.
const SETTLE: Duration = Duration::from_millis(160);
/// The picture sent to a provider: longest edge, then smaller until the PNG fits.
const SEND_EDGE: u32 = 1568;
const SEND_MAX_BYTES: usize = 4_000_000;
const THUMB_EDGE: u32 = 240;

/// The monitors of the pick in progress, by window label, with their scale factor.
static PICKING: Mutex<Option<HashMap<String, (Monitor, f64)>>> = Mutex::new(None);

fn picking() -> std::sync::MutexGuard<'static, Option<HashMap<String, (Monitor, f64)>>> {
    PICKING.lock().unwrap_or_else(|e| e.into_inner())
}

fn close_pickers(app: &AppHandle) {
    *picking() = None;
    for (label, w) in app.webview_windows() {
        if label.starts_with(PREFIX) {
            let _ = w.close();
        }
    }
}

fn picker(app: &AppHandle, i: usize, mon: &Monitor, scale: f64) -> tauri::Result<WebviewWindow> {
    // Same app data dir as every other window: one WebView2 environment (Orbit lesson 6).
    let w = crate::lock::locked(WebviewWindowBuilder::new(
        app,
        format!("{PREFIX}{i}"),
        WebviewUrl::App("region.html".into()),
    ))
    .title("Teko")
    .decorations(false)
    .transparent(true)
    .always_on_top(true)
    .skip_taskbar(true)
    .resizable(false)
    .shadow(false)
    .visible(false)
    .build()?;
    // Physical pixels: the builder only takes logical ones, which differ per monitor.
    w.set_position(PhysicalPosition::new(mon.x, mon.y))?;
    w.set_size(PhysicalSize::new(mon.w, mon.h))?;
    log(&format!(
        "picker {i}: {}x{} at {},{} scale {scale}",
        mon.w, mon.h, mon.x, mon.y
    ));
    w.show()?;
    Ok(w)
}

/// Starts the area picker: the bubble steps aside and a picker covers every monitor.
#[tauri::command]
pub fn screen_pick(app: AppHandle) -> Result<(), String> {
    if picking().is_some() {
        return Ok(());
    }
    let monitors = app.available_monitors().map_err(|e| {
        log(&format!("monitors failed: {e}"));
        "Teko could not see your screens.".to_string()
    })?;
    if monitors.is_empty() {
        return Err("Teko could not see your screens.".into());
    }
    bubble::close_with(&app, false);
    let mut by_label = HashMap::new();
    let mut first = None;
    for (i, m) in monitors.iter().enumerate() {
        let mon = Monitor {
            x: m.position().x,
            y: m.position().y,
            w: m.size().width,
            h: m.size().height,
        };
        let scale = m.scale_factor();
        match picker(&app, i, &mon, scale) {
            Ok(w) => {
                by_label.insert(format!("{PREFIX}{i}"), (mon, scale));
                first.get_or_insert(w);
            }
            Err(e) => {
                log(&format!("picker window failed: {e}"));
                *picking() = Some(by_label);
                close_pickers(&app);
                return Err("Teko could not open the area picker.".into());
            }
        }
    }
    *picking() = Some(by_label);
    if let Some(w) = first {
        let _ = w.set_focus();
    }
    Ok(())
}

#[tauri::command]
pub fn region_cancel(app: AppHandle) {
    close_pickers(&app);
}

/// The picker page reports the dragged rectangle (its CSS pixels). A click or a tiny drag is
/// ignored so the person can try again; returns whether the area was taken.
#[tauri::command]
pub fn region_done(app: AppHandle, window: WebviewWindow, x: f64, y: f64, w: f64, h: f64) -> bool {
    let Some((mon, scale)) = picking()
        .as_ref()
        .and_then(|m| m.get(window.label()).copied())
    else {
        return false;
    };
    let Some(area) = region::to_screen(&Dragged { x, y, w, h }, scale, &mon) else {
        return false;
    };
    close_pickers(&app);
    std::thread::spawn(move || {
        std::thread::sleep(SETTLE);
        let shot = screen::capture_rect(area.x, area.y, area.w, area.h);
        let _ = app.clone().run_on_main_thread(move || match shot {
            Ok(img) => {
                crate::sfx::play(&app, teko_core::sfx::Sfx::Shutter);
                pebble::react(&app, teko_core::life::TekoEvent::Captured);
                open_result(&app, &img)
            }
            Err(e) => {
                log(&format!("area capture failed: {e}"));
                open_notice(&app, "screen_failed");
            }
        });
    });
    true
}

/// A PNG small enough to send to a provider, or None when it cannot be made.
fn picture(img: &screen::Bgra) -> Option<Vec<u8>> {
    let mut edge = SEND_EDGE;
    loop {
        let png = screen::encode_png(&screen::downscale(img, edge)).ok()?;
        if png.len() <= SEND_MAX_BYTES || edge <= 480 {
            return Some(png);
        }
        edge = edge * 3 / 4;
    }
}

fn thumbnail(img: &screen::Bgra) -> Option<String> {
    let png = screen::encode_png(&screen::downscale(img, THUMB_EDGE)).ok()?;
    Some(format!("data:image/png;base64,{}", base64(&png)))
}

/// Reads the area's text and opens the bubble on it, with the picture kept for "Ask about the
/// picture". With no text, the bubble offers the picture alone.
fn open_result(app: &AppHandle, img: &screen::Bgra) {
    let s = app
        .state::<State>()
        .0
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone();
    let (text, notice) = match ocr::recognize(img, None) {
        Ok(t) if !t.text.trim().is_empty() => (t.text.trim().to_string(), None),
        Ok(_) => (String::new(), Some("no_text")),
        Err(e) => {
            log(&format!("ocr failed: {e:?}"));
            let code = match e {
                ocr::OcrError::NoLanguage => "ocr_language",
                _ => "ocr_failed",
            };
            (String::new(), Some(code))
        }
    };
    let anchor = bubble::anchor_or_cursor(pebble::summon(Mood::Thinking));
    let Some(thumb) = thumbnail(img) else {
        return open_notice(app, "screen_failed");
    };
    let open = bubble::Open::screen(&s, &text, thumb, notice);
    bubble::show(app, open, 0, anchor);
    if let Some(png) = picture(img) {
        bubble::set_picture(png);
    }
}

fn open_notice(app: &AppHandle, code: &'static str) {
    let s = app
        .state::<State>()
        .0
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone();
    let anchor = bubble::anchor_or_cursor(pebble::summon(Mood::Oops));
    bubble::show(app, bubble::Open::ask(&s, Some(code), None), 0, anchor);
}
