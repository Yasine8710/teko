//! Pebble wiring: one window owned by the main thread, docked per settings.

use crate::log;
use std::cell::RefCell;
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tauri::AppHandle;
use teko_core::dock::{beside, dock_origin, Rect};
use teko_core::life::{Gesture, TekoEvent};
use teko_core::settings::Settings;
use teko_pebble::activity::{self, Activity, Cue};
use teko_pebble::window::{cursor_pos, dpi_scale, primary_work_area, work_area_at, PebbleWindow};
use teko_pebble::{Mascot, Mood};

const PEBBLE_DIP: f32 = 72.0;
const MARGIN_DIP: f32 = 20.0;
const GAP_DIP: f32 = 12.0;

thread_local! {
    // The HWND belongs to the main thread; setup, tray callbacks and the wndproc all run there.
    static PEBBLE: RefCell<Option<PebbleWindow>> = const { RefCell::new(None) };
}

/// What Pebble is doing and when (ms since the first call) it last did anything: the machine's memory.
static ACT: Mutex<(Activity, u64)> = Mutex::new((Activity::Idle, 0));

fn now_ms() -> u64 {
    static EPOCH: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    EPOCH.get_or_init(Instant::now).elapsed().as_millis() as u64
}

fn act() -> std::sync::MutexGuard<'static, (Activity, u64)> {
    ACT.lock().unwrap_or_else(|e| e.into_inner())
}

/// The activity a mood put on screen, so ad-hoc mood calls keep the machine in step.
fn activity_of(m: Mood) -> Activity {
    match m {
        Mood::Idle => Activity::Idle,
        Mood::Listening => Activity::Listening,
        Mood::Thinking => Activity::Thinking,
        Mood::Happy => Activity::Happy,
        Mood::Oops => Activity::Failed,
        Mood::Sleeping => Activity::Asleep,
    }
}

fn touch(a: Activity) {
    *act() = (a, now_ms());
}

/// Sends a cue to Pebble's state machine and shows the pose that comes out (any thread).
pub fn cue(app: &AppHandle, c: Cue) {
    let app2 = app.clone();
    let _ = app.run_on_main_thread(move || {
        let (state, since) = *act();
        let (next, pose) = activity::step(state, c);
        let quiet = matches!(c, Cue::Tick(_));
        *act() = (next, if quiet { since } else { now_ms() });
        if let Some(m) = pose.mood {
            set_mood(m);
        }
        if let Some(e) = pose.react {
            with(|p| p.life_event(e));
        }
        drop(app2);
    });
}

/// Pebble flies to the top-left screen pixel (x, y), or back to its dock when `None` (any thread).
pub fn fly(app: &AppHandle, to: Option<(i32, i32)>) {
    let _ = app.run_on_main_thread(move || {
        with(|p| match to {
            Some((x, y)) => {
                p.show();
                p.fly_to(x, y);
            }
            None => p.dock(),
        })
    });
}

/// The shortcut was used: a sleeping Pebble wakes (any other state is left alone).
pub fn wake(app: &AppHandle) {
    if act().0 == Activity::Asleep {
        cue(app, Cue::Wake);
    }
}

/// Time passes for the state machine: settles Happy and Oops, and puts a resting Pebble to sleep.
/// Skipped while the bubble is open (the answer stays on screen as it was).
pub fn watch(app: &AppHandle) {
    touch(Activity::Idle);
    let app = app.clone();
    std::thread::spawn(move || loop {
        std::thread::sleep(Duration::from_secs(2));
        if crate::bubble::is_open() {
            continue;
        }
        let idle = now_ms().saturating_sub(act().1);
        cue(&app, Cue::Tick(idle));
    });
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

/// `rect` from any other thread: Kumo lives on the main thread, so it is asked there. Never call
/// it on the main thread (it would wait on itself; the timeout then gives None).
pub fn rect_off_main(app: &AppHandle) -> Option<Rect> {
    let (tx, rx) = std::sync::mpsc::channel();
    let _ = app.run_on_main_thread(move || {
        let _ = tx.send(rect());
    });
    rx.recv_timeout(Duration::from_millis(300)).ok().flatten()
}

/// Where Kumo is now (screen pixels), or None when it is hidden or missing. Main thread only.
pub fn rect() -> Option<Rect> {
    let mut r = None;
    with(|p| {
        if p.is_visible() {
            let (x, y) = p.position();
            let size = p.size() as i32;
            r = Some(Rect {
                left: x,
                top: y,
                right: x + size,
                bottom: y + size,
            });
        }
    });
    r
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
        touch(activity_of(mood));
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
    Mascot::SHOWN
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

/// Changes the mood in place and tells the state machine.
pub fn mood(mood: Mood) {
    touch(activity_of(mood));
    set_mood(mood);
}

fn set_mood(mood: Mood) {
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

/// Eyes on screen point `at`, or straight ahead.
pub fn look(at: Option<(i32, i32)>) {
    with(|p| {
        let _ = p.look_at(at);
    });
}

/// One of Kumo's moves now (the catch of a dropped file).
pub fn play(g: Gesture) {
    with(|p| p.play(g));
}

/// Kumo takes file drags (with a hook) or stops (None). Main thread.
pub fn accept_drops(hook: Option<Box<dyn Fn(teko_pebble::drop::Drag)>>) {
    with(|p| {
        if let Err(e) = teko_pebble::drop::accept(p.hwnd(), hook) {
            log(&format!("kumo drop target failed: {e}"));
        }
    });
}
