//! Guide: the voice command "show me how". Teko reads the names of the controls in the window in
//! front (never what is typed in them), asks the AI for the next step, and points at it with an
//! overlay and Pebble. The person picks how it runs (setting `guide_mode`, or a choice on screen):
//! they click each step, or Teko presses the safe ones through UI Automation while they watch.
//! Teko never types; text boxes, risky buttons and bank or sign-in windows stay the person's.
//! The pure parts live in `teko_core::guide`.

use crate::bubble::{ai_config, ai_request};
use crate::{log, pebble, read_aloud, State};
use serde_json::{json, Value};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::SeqCst};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tauri::{
    AppHandle, Emitter, Manager, PhysicalPosition, PhysicalSize, WebviewUrl, WebviewWindow,
    WebviewWindowBuilder,
};
use teko_ai::{stream_resilient, CancellationToken};
use teko_core::guide::{self, Element, Mode, ParseError, Raw, Reply, Step};
use teko_core::settings::{self as settings_file, Settings};
use teko_win::{foreground, input, uia};

const LABEL: &str = "guide";
/// Most UI nodes read from the window.
const NODES: usize = 600;
/// How long one step waits for the person before Teko gives up.
const WAIT: Duration = Duration::from_secs(90);
/// Let the voice command card settle before the first pointer appears.
const SETTLE: Duration = Duration::from_millis(1200);
/// How long the closing card stays.
const LINGER: Duration = Duration::from_millis(3200);
/// A click this close to a control (pixels) still counts as a click on it.
const SLACK: i32 = 6;
/// Pebble's size in pixels, as far as placing it beside a control needs.
const PEBBLE: i32 = 96;
/// Kumo's flight beside a control takes about 300 ms and a squash: then it looks at the control.
const LANDED: Duration = Duration::from_millis(420);
/// In Do it for me, how long a step shows before Teko presses it.
const TEKO_BEAT: Duration = Duration::from_millis(900);
/// Let Teko's press take effect before the screen is read again.
const AFTER_PRESS: Duration = Duration::from_millis(700);

/// The current run; 0 when none. A newer run or a stop makes older ones give up.
static RUN: AtomicU64 = AtomicU64::new(0);
/// The last event sent to the overlay, for a page that loads after it was sent.
static LAST: Mutex<Option<Value>> = Mutex::new(None);
/// The card picked on the choice screen, set by `guide_choice`.
static PICK: Mutex<Option<Mode>> = Mutex::new(None);
/// The "Always do this" switch on the choice screen.
static ALWAYS: AtomicBool = AtomicBool::new(false);

fn live(id: u64) -> bool {
    RUN.load(SeqCst) == id
}

fn settings(app: &AppHandle) -> Settings {
    app.state::<State>()
        .0
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
}

enum End {
    /// The goal was reached.
    Done,
    /// Something to tell the person.
    Notice(String),
    /// The person pressed Esc.
    Stopped,
    /// A newer guide or a stop took over.
    Superseded,
}

/// Starts showing the way to `goal` in the window the person is using. Returns at once.
/// `mode`: how the person already said it should run ("do it for me"); `None` asks or follows
/// the `guide_mode` setting.
pub fn begin(app: &AppHandle, target: isize, goal: String, mode: Option<Mode>) {
    let id = RUN.fetch_add(1, SeqCst) + 1;
    let app = app.clone();
    std::thread::spawn(move || {
        let text = match run(&app, id, target, &goal, mode) {
            End::Superseded => return,
            End::Stopped => None,
            End::Done => Some((true, "That's it. You're done.".to_string())),
            End::Notice(t) => Some((false, t)),
        };
        if let Some((ok, text)) = text.filter(|_| live(id)) {
            emit(&app, "guide://end", json!({"ok": ok, "text": text}));
            let until = Instant::now() + LINGER;
            while live(id) && Instant::now() < until {
                std::thread::sleep(Duration::from_millis(50));
            }
        }
        if RUN.compare_exchange(id, 0, SeqCst, SeqCst).is_ok() {
            hide(&app);
        }
    });
}

fn hide(app: &AppHandle) {
    if let Some(w) = app.get_webview_window(LABEL) {
        let _ = w.hide();
    }
    *LAST.lock().unwrap_or_else(|e| e.into_inner()) = None;
    pebble::fly(app, None);
    let _ = app.run_on_main_thread(|| pebble::look(None));
    read_aloud::stop_speech(app.clone());
}

fn emit(app: &AppHandle, event: &str, payload: Value) {
    *LAST.lock().unwrap_or_else(|e| e.into_inner()) =
        Some(json!({"event": event, "payload": payload.clone()}));
    let _ = app.emit_to(LABEL, event, payload);
}

/// What the overlay page missed: the last event, when it loaded late.
#[tauri::command]
pub fn guide_state() -> Option<Value> {
    LAST.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

/// Shows the way to `goal` in the window in front, without the voice command (for tests and
/// for a button that wants to start a guide).
#[tauri::command]
pub fn guide_start(app: AppHandle, goal: String) -> Result<(), String> {
    let goal = goal.trim();
    if goal.is_empty() || goal.chars().count() > 200 {
        return Err("Say what you want to learn, in a few words.".into());
    }
    begin(&app, foreground::get(), goal.to_string(), None);
    Ok(())
}

/// The choice screen: `mode` is "click" or "teko" when a card was pressed, empty when only the
/// "Always do this" switch changed.
#[tauri::command]
pub fn guide_choice(mode: String, always: bool) {
    ALWAYS.store(always, SeqCst);
    let m = Mode::from_setting(&mode);
    if m != Mode::Ask {
        *PICK.lock().unwrap_or_else(|e| e.into_inner()) = Some(m);
    }
}

/// Stops the guide and hides the overlay.
#[tauri::command]
pub fn guide_stop(app: AppHandle) {
    RUN.fetch_add(1, SeqCst);
    hide(&app);
}

fn run(app: &AppHandle, id: u64, target: isize, goal: &str, said: Option<Mode>) -> End {
    let s = settings(app);
    if !s.guide_enabled {
        return End::Notice("Guide is off. Turn it on in Settings > Voice.".into());
    }
    let Ok(cfg) = ai_config(&s) else {
        return End::Notice("Guide needs an AI key. Add one in Settings > AI.".into());
    };
    // The first look runs while the voice card settles and the choice screen is up.
    let first = {
        let (cfg, goal, lang) = (cfg.clone(), goal.to_string(), s.ui_lang.clone());
        std::thread::spawn(move || look(target, &cfg, &goal, &lang, &[]))
    };
    std::thread::sleep(SETTLE);
    let mode = match said.unwrap_or_else(|| Mode::from_setting(&s.guide_mode)) {
        Mode::Ask => match choose(app, id, goal) {
            Ok(m) => m,
            Err(end) => return end,
        },
        m => m,
    };
    let mut shown: Vec<String> = Vec::new();
    let mut first = Some(first);
    for _ in 0..guide::MAX_ROUNDS {
        if !live(id) {
            return End::Superseded;
        }
        let looked = match first.take() {
            Some(t) => t
                .join()
                .unwrap_or_else(|_| Err("I couldn't read the window.".into())),
            None => {
                let h = match foreground::get() {
                    0 => target,
                    h => h,
                };
                look(h, &cfg, goal, &s.ui_lang, &shown)
            }
        };
        let (h, title, frame, els, reply) = match looked {
            Ok(l) => l,
            Err(m) => return End::Notice(m),
        };
        for step in &reply.steps {
            if !live(id) {
                return End::Superseded;
            }
            let el = step
                .target
                .and_then(|t| els.iter().find(|e| e.id == t))
                .cloned();
            let by = match (&el, mode) {
                (Some(e), Mode::Teko) if guide::teko_may_press(e, &title) => By::Teko,
                (Some(_), Mode::Teko) => By::Yours,
                _ => By::Person,
            };
            match point_at(
                app,
                id,
                &s,
                h,
                shown.len() as u32 + 1,
                step,
                el.as_ref(),
                by,
                (mode == Mode::Teko).then_some(frame).flatten(),
            ) {
                Wait::Next | Wait::Due => {}
                Wait::Stop => return End::Stopped,
                Wait::TimedOut => {
                    return End::Notice("I stopped waiting. Ask again when you are ready.".into())
                }
                Wait::Superseded => return End::Superseded,
            }
            shown.push(step.say.clone());
            if el.is_some() {
                break; // the screen changed under the person's click: look again before the next step
            }
        }
        if reply.done {
            return End::Done;
        }
        std::thread::sleep(Duration::from_millis(500));
    }
    End::Notice("That took more steps than I can follow. Try a smaller goal.".into())
}

/// What one look at the window found: the window, its title, its rectangle (x, y, w, h), the
/// controls the AI may name, and the AI's reply.
type Looked = (
    isize,
    String,
    Option<(i32, i32, i32, i32)>,
    Vec<Element>,
    Reply,
);

/// Reads window `h` and asks the AI for the next steps.
fn look(
    h: isize,
    cfg: &teko_ai::ProviderConfig,
    goal: &str,
    lang: &str,
    shown: &[String],
) -> Result<Looked, String> {
    let nodes = uia::snapshot(h, NODES).unwrap_or_else(|e| {
        log(&format!("guide: could not read the window: {e}"));
        Vec::new()
    });
    let title = nodes.first().map(|n| n.name.clone()).unwrap_or_default();
    let frame = nodes
        .first()
        .filter(|n| n.rect.w > 0 && n.rect.h > 0)
        .map(|n| (n.rect.x, n.rect.y, n.rect.w, n.rect.h));
    let raw: Vec<Raw> = nodes
        .iter()
        .map(|n| Raw {
            name: n.name.clone(),
            kind: n.control_type.to_string(),
            x: n.rect.x,
            y: n.rect.y,
            w: n.rect.w,
            h: n.rect.h,
            password: n.is_password,
            enabled: n.is_enabled,
        })
        .collect();
    let els = guide::select(&raw);
    let prompt = guide::prompt(goal, lang, &title, shown, &els);
    let reply = ask(cfg, &prompt, &els)?;
    Ok((h, title, frame, els, reply))
}

/// Asks the AI for the next steps; one more try when the answer cannot be read.
fn ask(cfg: &teko_ai::ProviderConfig, prompt: &str, els: &[Element]) -> Result<Reply, String> {
    let req = ai_request(guide::SYSTEM.to_string(), prompt.to_string());
    for attempt in 0..2 {
        let token = CancellationToken::new();
        let text = tauri::async_runtime::block_on(stream_resilient(cfg, &req, &token, |_| {}))
            .map(|a| a.text)
            .map_err(|e| {
                log(&format!("guide: AI failed: {e:?}"));
                "I couldn't reach the AI. Check your key and connection.".to_string()
            })?;
        match guide::parse(&text, els) {
            Ok(r) => return Ok(r),
            Err(e) => log(&format!(
                "guide: could not read the steps (try {}): {}",
                attempt + 1,
                match e {
                    ParseError::NotJson => "not json",
                    ParseError::NoSteps => "no steps",
                }
            )),
        }
    }
    Err("I couldn't work out the steps. Try asking in other words.".into())
}

enum Wait {
    /// The person clicked.
    Next,
    /// The time given ran out (a step to read, or the pause before Teko presses).
    Due,
    Stop,
    TimedOut,
    Superseded,
}

/// Who presses the control of one step.
#[derive(Clone, Copy, PartialEq, Eq)]
enum By {
    /// The person; Teko only points (Show me).
    Person,
    /// Teko, after a moment to read (Do it for me).
    Teko,
    /// The person, in Do it for me: a text box, a risky button, or Teko could not press it.
    Yours,
}

/// Puts the overlay over the whole screen that holds `at`: the window, its origin, size and scale.
fn cover(
    app: &AppHandle,
    at: (i32, i32),
) -> Option<(WebviewWindow, PhysicalPosition<i32>, PhysicalSize<u32>, f64)> {
    let mon = app
        .monitor_from_point(f64::from(at.0), f64::from(at.1))
        .ok()
        .flatten()
        .or_else(|| app.primary_monitor().ok().flatten())?;
    let (origin, size) = (*mon.position(), *mon.size());
    let Ok(win) = overlay(app) else {
        log("guide: could not build the overlay");
        return None;
    };
    let _ = win.set_position(PhysicalPosition::new(origin.x, origin.y));
    let _ = win.set_size(PhysicalSize::new(size.width, size.height));
    Some((win, origin, size, mon.scale_factor()))
}

/// The choice screen: Show me or Do it for me. The overlay takes clicks only while it is up;
/// 1, 2 and Esc work too. "Always do this" saves the pick as the `guide_mode` setting.
fn choose(app: &AppHandle, id: u64, goal: &str) -> Result<Mode, End> {
    let at = input::cursor_pos().unwrap_or((0, 0));
    let Some((win, origin, size, scale)) = cover(app, at) else {
        return Err(End::Stopped);
    };
    *PICK.lock().unwrap_or_else(|e| e.into_inner()) = None;
    ALWAYS.store(false, SeqCst);
    let _ = win.set_ignore_cursor_events(false);
    let _ = win.show();
    emit(app, "guide://choose", json!({"goal": goal}));
    // Pebble sits above the question, centred; the page lays the cards out around the middle.
    let cx = origin.x + size.width as i32 / 2;
    let cy = origin.y + size.height as i32 / 2;
    pebble::fly(
        app,
        Some((cx - PEBBLE / 2, cy - (150.0 * scale) as i32 - PEBBLE)),
    );
    let start = Instant::now();
    let mut esc = input::escape_down();
    let mut keys = [input::digit_down(1), input::digit_down(2)];
    let picked = loop {
        if !live(id) {
            break Err(End::Superseded);
        }
        if let Some(m) = PICK.lock().unwrap_or_else(|e| e.into_inner()).take() {
            break Ok(m);
        }
        let e = input::escape_down();
        if e && !esc {
            break Err(End::Stopped);
        }
        esc = e;
        let now = [input::digit_down(1), input::digit_down(2)];
        if now[0] && !keys[0] {
            break Ok(Mode::Click);
        }
        if now[1] && !keys[1] {
            break Ok(Mode::Teko);
        }
        keys = now;
        if start.elapsed() > WAIT {
            break Err(End::Notice(
                "I stopped waiting. Ask again when you are ready.".into(),
            ));
        }
        std::thread::sleep(Duration::from_millis(30));
    };
    let _ = win.set_ignore_cursor_events(true);
    let mode = picked?;
    emit(
        app,
        "guide://picked",
        json!({"mode": if mode == Mode::Teko { "teko" } else { "click" }}),
    );
    if ALWAYS.load(SeqCst) {
        remember(app, mode);
    }
    pebble::fly(app, None);
    std::thread::sleep(Duration::from_millis(650)); // the picked card's animation
    Ok(mode)
}

/// Saves the pick from the choice screen as the setting, so the question is not asked again.
fn remember(app: &AppHandle, mode: Mode) {
    let snapshot = {
        let st = app.state::<State>();
        let mut s = st.0.lock().unwrap_or_else(|e| e.into_inner());
        s.guide_mode = if mode == Mode::Teko { "teko" } else { "click" }.into();
        s.clone()
    };
    if let Err(e) = settings_file::save(&settings_file::default_path(), &snapshot) {
        log(&format!("guide: could not save the mode: {e}"));
    }
}

fn overlay(app: &AppHandle) -> tauri::Result<WebviewWindow> {
    if let Some(w) = app.get_webview_window(LABEL) {
        return Ok(w);
    }
    crate::lock::locked(WebviewWindowBuilder::new(
        app,
        LABEL,
        WebviewUrl::App("guide.html".into()),
    ))
    .title("Teko guide")
    .transparent(true)
    .decorations(false)
    .always_on_top(true)
    .skip_taskbar(true)
    .shadow(false)
    .resizable(false)
    .visible(false)
    .focusable(false)
    .inner_size(400.0, 300.0)
    .build()
}

/// Shows one step (on the screen the control is on), then waits: for the person's click on the
/// control, or, when Teko presses it, a moment to read before the press. A step without a control
/// waits for a click anywhere or enough time to read it.
#[allow(clippy::too_many_arguments)] // all of it is one step's context
fn point_at(
    app: &AppHandle,
    id: u64,
    s: &Settings,
    h: isize,
    n: u32,
    step: &Step,
    el: Option<&Element>,
    by: By,
    frame: Option<(i32, i32, i32, i32)>,
) -> Wait {
    let cursor = input::cursor_pos();
    let anchor = el.map_or(cursor.unwrap_or((0, 0)), |e| (e.x + e.w / 2, e.y + e.h / 2));
    let Some((win, origin, size, _)) = cover(app, anchor) else {
        return Wait::Stop;
    };
    let _ = win.set_ignore_cursor_events(true);
    let _ = win.show();
    let read = if by == By::Teko {
        TEKO_BEAT // the person asked Teko to do it: just long enough to see what it presses
    } else {
        Duration::from_millis((1400 + 35 * step.say.chars().count() as u64).min(4000))
    };
    let rel = |x: i32, y: i32| json!({"x": x - origin.x, "y": y - origin.y});
    let show = |by: By| {
        emit(
            app,
            "guide://show",
            json!({
                "n": n,
                "say": step.say,
                "from": cursor.map_or(Value::Null, |(x, y)| rel(x, y)),
                "to": el.map_or(Value::Null, |e| json!({
                    "x": e.x - origin.x, "y": e.y - origin.y, "w": e.w, "h": e.h,
                })),
                "by": match by {
                    By::Person => Value::Null,
                    By::Teko => json!("teko"),
                    By::Yours => json!("yours"),
                },
                "read": read.as_millis() as u64,
                // Do it for me: the window Teko is driving gets a glowing frame.
                "frame": frame.map_or(Value::Null, |(x, y, w, h)| json!({
                    "x": x - origin.x, "y": y - origin.y, "w": w, "h": h,
                })),
            }),
        )
    };
    show(by);
    if let Some(e) = el {
        let right = origin.x + size.width as i32;
        let bottom = origin.y + size.height as i32;
        let x = if e.x + e.w + 10 + PEBBLE <= right {
            e.x + e.w + 10
        } else {
            (e.x - 10 - PEBBLE).max(origin.x)
        };
        let y = (e.y + e.h / 2 - PEBBLE / 2).clamp(origin.y, (bottom - PEBBLE).max(origin.y));
        pebble::fly(app, Some((x, y)));
        let (at, a) = ((e.x + e.w / 2, e.y + e.h / 2), app.clone());
        std::thread::spawn(move || {
            std::thread::sleep(LANDED);
            let _ = a.run_on_main_thread(move || pebble::look(Some(at)));
        });
    }
    if s.guide_voice {
        read_aloud::narrate(app, &step.say);
    }
    let Some(e) = el.filter(|_| by == By::Teko) else {
        let due = el
            .is_none()
            .then(|| Duration::from_millis(3500 + 45 * step.say.chars().count() as u64));
        return wait(id, el, due);
    };
    match wait(id, el, Some(read)) {
        Wait::Due => {}
        other => return other, // the person clicking it first counts too
    }
    emit(app, "guide://tap", json!({}));
    match uia::press_at(h, e.x + e.w / 2, e.y + e.h / 2, &e.name) {
        Ok(uia::Pressed::Done { .. }) => {
            std::thread::sleep(AFTER_PRESS);
            Wait::Next
        }
        other => {
            log(&format!(
                "guide: could not press the control ({}), handing it back",
                if other.is_err() { "error" } else { "not found" }
            ));
            show(By::Yours);
            wait(id, el, None)
        }
    }
}

/// Waits for a click on `el` (anywhere when there is none), Esc, a newer run, or `due`.
fn wait(id: u64, el: Option<&Element>, due: Option<Duration>) -> Wait {
    let start = Instant::now();
    let mut was_down = input::left_button_down();
    let mut esc = input::escape_down(); // an Esc already held does not count
    loop {
        if !live(id) {
            return Wait::Superseded;
        }
        let e = input::escape_down();
        if e && !esc {
            return Wait::Stop;
        }
        esc = e;
        let down = input::left_button_down();
        if down && !was_down {
            let inside = el.is_none_or(|e| {
                input::cursor_pos().is_some_and(|(x, y)| {
                    x >= e.x - SLACK
                        && x <= e.x + e.w + SLACK
                        && y >= e.y - SLACK
                        && y <= e.y + e.h + SLACK
                })
            });
            if inside {
                std::thread::sleep(Duration::from_millis(450)); // let the click take effect
                return Wait::Next;
            }
        }
        was_down = down;
        if due.is_some_and(|d| start.elapsed() > d) {
            return Wait::Due;
        }
        if start.elapsed() > WAIT {
            return Wait::TimedOut;
        }
        std::thread::sleep(Duration::from_millis(30));
    }
}
