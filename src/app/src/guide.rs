//! Guide: the voice command "show me how". Teko reads the names of the controls in the window in
//! front (never what is typed in them), asks the AI for the next step, and points at it with an
//! overlay and Pebble. The person does every click; Teko never clicks or types for them. The
//! pure parts live in `teko_core::guide`.

use crate::bubble::{ai_config, ai_request};
use crate::{log, pebble, read_aloud, State};
use serde_json::{json, Value};
use std::sync::atomic::{AtomicU64, Ordering::SeqCst};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tauri::{
    AppHandle, Emitter, Manager, PhysicalPosition, PhysicalSize, WebviewUrl, WebviewWindow,
    WebviewWindowBuilder,
};
use teko_ai::{stream_resilient, CancellationToken};
use teko_core::guide::{self, Element, ParseError, Raw, Reply, Step};
use teko_core::settings::Settings;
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

/// The current run; 0 when none. A newer run or a stop makes older ones give up.
static RUN: AtomicU64 = AtomicU64::new(0);
/// The last event sent to the overlay, for a page that loads after it was sent.
static LAST: Mutex<Option<Value>> = Mutex::new(None);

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
pub fn begin(app: &AppHandle, target: isize, goal: String) {
    let id = RUN.fetch_add(1, SeqCst) + 1;
    let app = app.clone();
    std::thread::spawn(move || {
        let text = match run(&app, id, target, &goal) {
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
    begin(&app, foreground::get(), goal.to_string());
    Ok(())
}

/// Stops the guide and hides the overlay.
#[tauri::command]
pub fn guide_stop(app: AppHandle) {
    RUN.fetch_add(1, SeqCst);
    hide(&app);
}

fn run(app: &AppHandle, id: u64, target: isize, goal: &str) -> End {
    let s = settings(app);
    if !s.guide_enabled {
        return End::Notice("Guide is off. Turn it on in Settings > Voice.".into());
    }
    let Ok(cfg) = ai_config(&s) else {
        return End::Notice("Guide needs an AI key. Add one in Settings > AI.".into());
    };
    std::thread::sleep(SETTLE);
    let mut shown: Vec<String> = Vec::new();
    for _ in 0..guide::MAX_ROUNDS {
        if !live(id) {
            return End::Superseded;
        }
        let h = match foreground::get() {
            0 => target,
            h => h,
        };
        let nodes = uia::snapshot(h, NODES).unwrap_or_else(|e| {
            log(&format!("guide: could not read the window: {e}"));
            Vec::new()
        });
        let title = nodes.first().map(|n| n.name.clone()).unwrap_or_default();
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
        let prompt = guide::prompt(goal, &s.ui_lang, &title, &shown, &els);
        let reply = match ask(&cfg, &prompt, &els) {
            Ok(r) => r,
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
            match point_at(app, id, &s, shown.len() as u32 + 1, step, el.as_ref()) {
                Wait::Next => {}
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
    Next,
    Stop,
    TimedOut,
    Superseded,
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

/// Shows one step (on the screen the control is on), then waits for the person: a click on the
/// control, or, for a step without a control, a click anywhere or enough time to read it.
fn point_at(
    app: &AppHandle,
    id: u64,
    s: &Settings,
    n: u32,
    step: &Step,
    el: Option<&Element>,
) -> Wait {
    let cursor = input::cursor_pos();
    let anchor = el.map_or(cursor.unwrap_or((0, 0)), |e| (e.x + e.w / 2, e.y + e.h / 2));
    let Some(mon) = app
        .monitor_from_point(f64::from(anchor.0), f64::from(anchor.1))
        .ok()
        .flatten()
        .or_else(|| app.primary_monitor().ok().flatten())
    else {
        return Wait::Stop;
    };
    let (origin, size) = (*mon.position(), *mon.size());
    let Ok(win) = overlay(app) else {
        log("guide: could not build the overlay");
        return Wait::Stop;
    };
    let _ = win.set_position(PhysicalPosition::new(origin.x, origin.y));
    let _ = win.set_size(PhysicalSize::new(size.width, size.height));
    let _ = win.set_ignore_cursor_events(true);
    let _ = win.show();
    let rel = |x: i32, y: i32| json!({"x": x - origin.x, "y": y - origin.y});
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
        }),
    );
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
    }
    if s.guide_voice {
        read_aloud::narrate(app, &step.say);
    }
    wait(id, step, el)
}

fn wait(id: u64, step: &Step, el: Option<&Element>) -> Wait {
    let start = Instant::now();
    let read = Duration::from_millis(3500 + 45 * step.say.chars().count() as u64);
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
        if el.is_none() && start.elapsed() > read {
            return Wait::Next;
        }
        if start.elapsed() > WAIT {
            return Wait::TimedOut;
        }
        std::thread::sleep(Duration::from_millis(30));
    }
}
