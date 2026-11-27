//! Voice command: one shortcut, Pebble listens, the person says what they want, Pebble does it.
//!
//! The flow: record (until the person stops talking) -> one AI call that returns the steps ->
//! check them (refusals, which files, what needs a yes) -> ask once if something cannot be undone
//! -> run them with native Windows calls -> say what was done, with Undo where it can be.
//! Esc stops it at any moment. Nothing here takes a screenshot.

use crate::{bubble, log, pebble, State};
use serde::Serialize;
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::{mpsc, Mutex};
use std::time::Duration;
use tauri::{
    AppHandle, Emitter, Manager, PhysicalPosition, PhysicalSize, WebviewUrl, WebviewWindow,
    WebviewWindowBuilder,
};
use teko_ai::agent as ai;
use teko_ai::CancellationToken;
use teko_core::command::{self, Call, FileAction, MuteMode, Plan, Prepared, Step};
use teko_core::dock::{menu_window, Rect};
use teko_core::endpoint::{Endpoint, Event as Heard};
use teko_core::life::TekoEvent;
use teko_core::sfx::Sfx;
use teko_pebble::window::work_area_at;
use teko_pebble::Mood;
use teko_win::audio::Recorder;
use teko_win::control::{self, Undo};
use teko_win::{foreground, input, uia};

const LABEL: &str = "agent";
/// The window, in CSS pixels: the card above, Pebble and its ring at the lower right.
const W: f64 = 440.0;
const H: f64 = 500.0;
const PEBBLE_FROM_RIGHT: f64 = 70.0;
const PEBBLE_FROM_BOTTOM: f64 = 70.0;
/// A recording shorter than this (16 kHz 16-bit mono) is a fumbled press, not a command.
const MIN_WAV_BYTES: usize = 44 + 16_000 * 2 * 3 / 10;
/// How long the card stays after a finished command.
const LINGER: Duration = Duration::from_secs(9);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Phase {
    Listening,
    Thinking,
    Asking,
    Working,
    Finished,
}

struct Run {
    id: u64,
    token: CancellationToken,
    /// The window the command is about: the one in front when the shortcut was pressed.
    target: isize,
    phase: Phase,
    recorder: Option<Recorder>,
    undo: Vec<Undo>,
    decide: Option<mpsc::Sender<bool>>,
    pebble: Rect,
    /// Everything the page has been told, so a page that loads late can catch up.
    log: Vec<(String, Value)>,
}

static RUN: Mutex<Option<Run>> = Mutex::new(None);
static NEXT: Mutex<u64> = Mutex::new(0);

fn run() -> std::sync::MutexGuard<'static, Option<Run>> {
    RUN.lock().unwrap_or_else(|e| e.into_inner())
}

fn settings(app: &AppHandle) -> teko_core::settings::Settings {
    app.state::<State>()
        .0
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
}

fn emit(app: &AppHandle, id: u64, event: &str, payload: Value) {
    if let Some(r) = run().as_mut().filter(|r| r.id == id) {
        if event != "agent://level" {
            r.log.push((event.to_string(), payload.clone()));
        }
    }
    let _ = app.emit_to(LABEL, event, payload);
}

fn state(app: &AppHandle, id: u64, state: &str, text: &str) {
    emit(
        app,
        id,
        "agent://state",
        json!({"state": state, "text": text}),
    );
}

fn current(id: u64) -> bool {
    run().as_ref().is_some_and(|r| r.id == id)
}

fn set_phase(id: u64, p: Phase) -> bool {
    match run().as_mut().filter(|r| r.id == id) {
        Some(r) => {
            r.phase = p;
            true
        }
        None => false,
    }
}

// ---------------------------------------------------------------- the window

fn window(app: &AppHandle) -> tauri::Result<WebviewWindow> {
    if let Some(w) = app.get_webview_window(LABEL) {
        return Ok(w);
    }
    crate::lock::locked(WebviewWindowBuilder::new(
        app,
        LABEL,
        WebviewUrl::App("agent.html".into()),
    ))
    .title("Teko command")
    .transparent(true)
    .decorations(false)
    .always_on_top(true)
    .skip_taskbar(true)
    .shadow(false)
    .resizable(false)
    .visible(false)
    .focusable(false) // the person's app keeps the keyboard while Pebble listens and works
    .inner_size(W, H)
    .build()
}

#[derive(Serialize)]
pub struct Anchor {
    x: f64,
    y: f64,
}

/// Sizes and places the window so Pebble sits at its lower right; says where Pebble is inside it.
#[tauri::command]
pub fn agent_place(app: AppHandle) -> Option<Anchor> {
    let win = app.get_webview_window(LABEL)?;
    let scale = win.scale_factor().unwrap_or(1.0);
    let p = run().as_ref().map(|r| r.pebble)?;
    let c = ((p.left + p.right) / 2, (p.top + p.bottom) / 2);
    let px = |v: f64| (v * scale).round() as i32;
    let need = [
        px(W - PEBBLE_FROM_RIGHT),
        px(PEBBLE_FROM_RIGHT),
        px(H - PEBBLE_FROM_BOTTOM),
        px(PEBBLE_FROM_BOTTOM),
    ];
    let (rect, anchor) = menu_window(c, need, work_area_at(c.0, c.1));
    let _ = win.set_size(PhysicalSize::new(
        (rect.right - rect.left) as u32,
        (rect.bottom - rect.top) as u32,
    ));
    let _ = win.set_position(PhysicalPosition::new(rect.left, rect.top));
    Some(Anchor {
        x: f64::from(anchor.0) / scale,
        y: f64::from(anchor.1) / scale,
    })
}

/// The ring's "Voice command" choice: the bubble steps aside and Pebble starts listening.
#[tauri::command]
pub fn agent_start(app: AppHandle) {
    bubble::close_with(&app, false);
    crate::lock::off_callback(move || toggle(&app));
}

/// What the page missed: every event of the current command so far.
#[tauri::command]
pub fn agent_state() -> Vec<(String, Value)> {
    run().as_ref().map(|r| r.log.clone()).unwrap_or_default()
}

// ---------------------------------------------------------------- the shortcut

/// The shortcut: starts listening; while listening it means "that's all, go"; while working it stops.
pub fn toggle(app: &AppHandle) {
    let phase = run().as_ref().map(|r| (r.id, r.phase));
    match phase {
        None | Some((_, Phase::Finished)) => {
            close(app);
            start(app);
        }
        Some((id, Phase::Listening)) => {
            let app = app.clone();
            std::thread::spawn(move || finish_listening(&app, id, false));
        }
        Some((_, _)) => cancel(app),
    }
}

fn notice(app: &AppHandle, id: u64, text: &str, sound: Sfx) {
    crate::sfx::play(app, sound);
    state(app, id, "notice", text);
    set_phase(id, Phase::Finished);
    pebble::react(app, TekoEvent::Error);
    linger(app, id);
}

fn start(app: &AppHandle) {
    let s = settings(app);
    let id = {
        let mut n = NEXT.lock().unwrap_or_else(|e| e.into_inner());
        *n += 1;
        *n
    };
    let target = foreground::get();
    // Pebble flies in first so the card opens around it.
    crate::sfx::play(app, Sfx::ListenStart);
    let landed = pebble::summon(Mood::Listening);
    let pebble_rect = bubble::anchor_or_cursor(landed);
    pebble::react(app, TekoEvent::Listening);
    *run() = Some(Run {
        id,
        token: CancellationToken::new(),
        target,
        phase: Phase::Listening,
        recorder: None,
        undo: Vec::new(),
        decide: None,
        pebble: pebble_rect,
        log: Vec::new(),
    });
    match window(app) {
        Ok(w) => {
            let _ = w.show();
        }
        Err(e) => log(&format!("agent window failed: {e}")),
    }
    watch_escape(app, id);
    if !s.command_enabled {
        return notice(
            app,
            id,
            "Voice commands are switched off in Settings.",
            Sfx::Oops,
        );
    }
    if s.provider != "gemini" {
        return notice(
            app,
            id,
            "Voice commands need Gemini as the AI provider for now.",
            Sfx::Oops,
        );
    }
    if let Err(code) = bubble::ai_config(&s) {
        let msg = if code == "no_key" {
            "Add your Gemini key in Settings first."
        } else {
            "Teko couldn't read your key."
        };
        return notice(app, id, msg, Sfx::Oops);
    }
    let device = (!s.mic.is_empty()).then(|| s.mic.clone());
    let started =
        Recorder::start(device.clone(), level_callback(app, id)).or_else(|e| match (&device, &e) {
            (Some(_), teko_win::audio::AudioError::NoMicrophone) => {
                Recorder::start(None, level_callback(app, id))
            }
            _ => Err(e),
        });
    match started {
        Ok(r) => {
            if let Some(x) = run().as_mut().filter(|x| x.id == id) {
                x.recorder = Some(r);
            }
            state(app, id, "listening", "");
        }
        Err(e) => {
            log(&format!("microphone failed: {e}"));
            let said = match e {
                teko_win::audio::AudioError::Muted => e.to_string(),
                _ => "I couldn't open the microphone. Check it in Settings > Voice.".to_string(),
            };
            notice(app, id, &said, Sfx::Oops);
        }
    }
}

/// Called about 20 times a second with the microphone level: moves the ring, and says when the
/// person has finished talking.
fn level_callback(app: &AppHandle, id: u64) -> impl FnMut(f32) + Send + 'static {
    let a = app.clone();
    let mut endpoint = Endpoint::new();
    move |level: f32| {
        emit(&a, id, "agent://level", json!({"v": level}));
        let done = match endpoint.push(level) {
            Heard::Done => Some(false),
            Heard::NoSpeech => Some(true),
            Heard::Speaking | Heard::Listening => None,
        };
        if let Some(silent) = done {
            // Stopping joins the capture thread this runs on: do it somewhere else.
            let a = a.clone();
            std::thread::spawn(move || finish_listening(&a, id, silent));
        }
    }
}

/// Esc anywhere stops the command: the kill switch.
fn watch_escape(app: &AppHandle, id: u64) {
    let app = app.clone();
    std::thread::spawn(move || {
        let mut was = input::escape_down();
        while current(id) {
            let down = input::escape_down();
            if down && !was {
                let finished = run().as_ref().is_some_and(|r| r.phase == Phase::Finished);
                if finished {
                    close(&app);
                } else {
                    cancel(&app);
                }
                return;
            }
            was = down;
            std::thread::sleep(Duration::from_millis(20));
        }
    });
}

// ---------------------------------------------------------------- listening to planning

fn finish_listening(app: &AppHandle, id: u64, silent: bool) {
    let rec = {
        let mut g = run();
        let Some(r) = g
            .as_mut()
            .filter(|r| r.id == id && r.phase == Phase::Listening)
        else {
            return;
        };
        r.phase = Phase::Thinking;
        r.recorder.take()
    };
    let wav = rec.map(|r| r.stop());
    let wav = match wav {
        Some(Ok(w)) if !silent && w.len() >= MIN_WAV_BYTES => w,
        other => {
            // Say why when the microphone sent nothing at all, instead of blaming the person.
            let dead = matches!(&other, Some(Ok(w)) if teko_win::audio::wav_peak(w) < 0.0005);
            log(&format!("heard nothing (silent microphone: {dead})"));
            let said = if dead {
                "Your microphone sends no sound at all. Check that it is not muted (Settings > System > Sound > Input) and that the right one is chosen in Settings > Voice."
            } else {
                "I didn't hear anything. Press the shortcut and try again."
            };
            return notice(app, id, said, Sfx::Oops);
        }
    };
    state(app, id, "thinking", "");
    pebble::mood(Mood::Thinking);
    pebble::react(app, TekoEvent::Thinking);
    let app = app.clone();
    tauri::async_runtime::spawn(async move { plan_and_run(&app, id, wav).await });
}

fn plain_error(e: &teko_ai::AiError, lang: &str) -> String {
    e.user_message(lang)
}

async fn plan_and_run(app: &AppHandle, id: u64, wav: Vec<u8>) {
    let s = settings(app);
    let Ok(cfg) = bubble::ai_config(&s) else {
        return notice(app, id, "Add your Gemini key in Settings first.", Sfx::Oops);
    };
    let token = match run().as_ref().filter(|r| r.id == id) {
        Some(r) => r.token.clone(),
        None => return,
    };
    let calls = match ai::plan(
        &cfg,
        command::SYSTEM,
        &command::declarations(),
        ai::Input::Audio(&wav),
        &token,
    )
    .await
    {
        Ok(c) => c,
        Err(teko_ai::AiError::Cancelled) => return,
        Err(e) => {
            log(&format!("command planning failed: {e:?}"));
            return notice(app, id, &plain_error(&e, &s.ui_lang), Sfx::Oops);
        }
    };
    let calls: Vec<Call> = calls
        .into_iter()
        .map(|c| Call {
            name: c.name,
            args: c.args,
        })
        .collect();
    let plan = match Plan::from_calls(&calls) {
        Ok(p) => p,
        Err(e) => {
            log(&format!("command plan rejected: {e:?}"));
            return notice(
                app,
                id,
                "I didn't understand that. Try saying it another way.",
                Sfx::Oops,
            );
        }
    };
    let (target, a) = (run().as_ref().map_or(0, |r| r.target), app.clone());
    // Resolving files and the screen's context touches Windows: off the async thread.
    let prepared = tauri::async_runtime::spawn_blocking(move || {
        let ctx = control::context(target);
        command::prepare(plan, &ctx, &|q| {
            control::find(q, 12)
                .into_iter()
                .map(|p| p.to_string_lossy().into_owned())
                .collect()
        })
    })
    .await;
    let _ = a;
    let prepared = match prepared {
        Ok(Ok(p)) => p,
        Ok(Err(reason)) => {
            // The heard line still helps: say what was understood, then why not.
            if let Some(h) = calls
                .iter()
                .find(|c| c.name == "heard")
                .and_then(|c| c.args["text"].as_str())
            {
                emit(app, id, "agent://plan", json!({"heard": h, "steps": []}));
            }
            return refuse(app, id, &reason);
        }
        Err(_) => {
            return notice(
                app,
                id,
                "Something went wrong while checking that.",
                Sfx::Oops,
            )
        }
    };
    if !current(id) {
        return;
    }
    let steps: Vec<Value> = prepared
        .plan
        .actions()
        .map(|st| json!({"text": st.describe(), "ask": st.risk() == command::Risk::Ask}))
        .collect();
    emit(
        app,
        id,
        "agent://plan",
        json!({"heard": prepared.plan.heard().unwrap_or(""), "steps": steps}),
    );
    crate::sfx::play(app, Sfx::PlanReady);
    if prepared.ask.is_empty() {
        return execute(app, id, prepared).await;
    }
    // One question for the whole plan.
    let (tx, rx) = mpsc::channel::<bool>();
    {
        let mut g = run();
        let Some(r) = g.as_mut().filter(|r| r.id == id) else {
            return;
        };
        r.phase = Phase::Asking;
        r.decide = Some(tx);
    }
    let items: Vec<Value> = prepared
        .ask
        .iter()
        .map(|a| json!({"title": a.title, "detail": a.detail}))
        .collect();
    crate::sfx::play(app, Sfx::Ask);
    emit(app, id, "agent://ask", json!({"items": items}));
    if let Some(w) = app.get_webview_window(LABEL) {
        let _ = w.set_focusable(true);
        let _ = w.set_focus();
    }
    let yes = tauri::async_runtime::spawn_blocking(move || {
        rx.recv_timeout(Duration::from_secs(120)).unwrap_or(false)
    })
    .await
    .unwrap_or(false);
    if let Some(w) = app.get_webview_window(LABEL) {
        let _ = w.set_focusable(false);
    }
    if !current(id) {
        return;
    }
    if let Some(r) = run().as_mut().filter(|r| r.id == id) {
        r.decide = None;
    }
    if yes {
        // The person's own window gets the keyboard back before anything is typed or pressed.
        let target = run().as_ref().map_or(0, |r| r.target);
        let _ = tauri::async_runtime::spawn_blocking(move || {
            foreground::restore(target, Duration::from_millis(800))
        })
        .await;
        execute(app, id, prepared).await;
    } else {
        stopped(app, id, "Cancelled. Nothing was changed.");
    }
}

fn refuse(app: &AppHandle, id: u64, reason: &str) {
    crate::sfx::play(app, Sfx::Refuse);
    state(app, id, "refused", reason);
    set_phase(id, Phase::Finished);
    pebble::react(app, TekoEvent::Error);
    linger(app, id);
}

fn stopped(app: &AppHandle, id: u64, text: &str) {
    crate::sfx::play(app, Sfx::Oops);
    state(app, id, "stopped", text);
    set_phase(id, Phase::Finished);
    linger(app, id);
}

/// Decision from the card (Enter or Esc in the window, or its buttons).
#[tauri::command]
pub fn agent_decide(yes: bool) {
    if let Some(tx) = run().as_ref().and_then(|r| r.decide.clone()) {
        let _ = tx.send(yes);
    }
}

#[tauri::command]
pub fn agent_cancel(app: AppHandle) {
    let finished = run().as_ref().is_some_and(|r| r.phase == Phase::Finished);
    if finished {
        close(&app);
    } else {
        cancel(&app);
    }
}

// ---------------------------------------------------------------- running

async fn execute(app: &AppHandle, id: u64, prepared: Prepared) {
    if !set_phase(id, Phase::Working) {
        return;
    }
    state(app, id, "working", "");
    pebble::mood(Mood::Idle);
    let (app2, token) = (
        app.clone(),
        run().as_ref().map(|r| (r.token.clone(), r.target)),
    );
    let Some((token, mut target)) = token else {
        return;
    };
    let outcome = tauri::async_runtime::spawn_blocking(move || {
        let mut done: Vec<String> = Vec::new();
        let mut shown = 0usize;
        let mut work = Work::default();
        let steps = &prepared.plan.steps;
        for (i, step) in steps.iter().enumerate() {
            if matches!(step, Step::Heard(_) | Step::Refuse(_)) {
                continue;
            }
            if token.is_cancelled() || !current(id) {
                return (done, Some("Stopped.".to_string()));
            }
            emit(
                &app2,
                id,
                "agent://step",
                json!({"i": shown, "state": "run"}),
            );
            let mut undo: Vec<Undo> = Vec::new();
            // The window may have changed since the plan was checked: check where it acts now.
            let refused = step
                .touches_screen()
                .then(|| command::refusal_for(step, &control::context(target)))
                .flatten();
            let before = foreground::get();
            let result = match refused {
                Some(why) => Err(why),
                None => run_step(
                    &app2,
                    target,
                    step,
                    &prepared.files[i],
                    &mut undo,
                    &mut work,
                ),
            };
            if result.is_ok()
                && step.opens_window()
                && steps[i + 1..].iter().any(Step::touches_screen)
            {
                let now = control::wait_new_foreground(before, Duration::from_secs(10));
                if now != before {
                    target = now;
                }
            }
            if let Some(r) = run().as_mut().filter(|r| r.id == id) {
                r.undo.extend(undo);
            }
            match result {
                Ok(text) => {
                    crate::sfx::play(&app2, Sfx::step(shown));
                    emit(
                        &app2,
                        id,
                        "agent://step",
                        json!({"i": shown, "state": "done", "how": text}),
                    );
                    done.push(text);
                    shown += 1;
                }
                Err(why) => {
                    emit(
                        &app2,
                        id,
                        "agent://step",
                        json!({"i": shown, "state": "fail", "how": why}),
                    );
                    return (done, Some(why));
                }
            }
        }
        (done, None)
    })
    .await;
    if !current(id) {
        return;
    }
    let Ok((done, failure)) = outcome else {
        return notice(app, id, "Something went wrong while doing that.", Sfx::Oops);
    };
    let undoable = run().as_ref().is_some_and(|r| !r.undo.is_empty());
    set_phase(id, Phase::Finished);
    match failure {
        None => {
            crate::sfx::play(app, Sfx::AllDone);
            pebble::mood(Mood::Happy);
            pebble::react(app, TekoEvent::Answer);
            let text = if done.len() == 1 {
                done[0].clone()
            } else {
                format!("Done: {}.", done.join(", ").to_lowercase())
            };
            emit(
                app,
                id,
                "agent://result",
                json!({"ok": true, "text": text, "undoable": undoable}),
            );
        }
        Some(why) => {
            crate::sfx::play(app, Sfx::Oops);
            pebble::mood(Mood::Oops);
            pebble::react(app, TekoEvent::Error);
            let did = if done.is_empty() {
                "Nothing was changed.".to_string()
            } else {
                format!("Already done: {}.", done.join(", ").to_lowercase())
            };
            emit(
                app,
                id,
                "agent://result",
                json!({"ok": false, "text": format!("{why} {did}"), "undoable": undoable}),
            );
        }
    }
    linger(app, id);
}

/// What one command has made so far: its folder and the files it wrote there.
#[derive(Default)]
struct Work {
    folder: Option<PathBuf>,
    written: Vec<PathBuf>,
}

fn run_step(
    app: &AppHandle,
    target: isize,
    step: &Step,
    files: &[String],
    undo: &mut Vec<Undo>,
    work: &mut Work,
) -> Result<String, String> {
    let folder = work.folder.clone().ok_or("I lost track of the folder.");
    match step {
        Step::Folder { place, name } => {
            work.folder = Some(control::make_folder(*place, name)?);
            Ok(format!("Made the folder {name}"))
        }
        Step::WriteFile { name, content } => {
            let dir = folder?;
            let again = work.written.contains(&dir.join(name));
            let path = control::write_file(&dir, name, content, again)?;
            if !again {
                work.written.push(path);
            }
            Ok(format!("Wrote {name}"))
        }
        Step::OpenFolder(opener) => control::open_folder_in(&folder?, *opener),
        Step::Serve(page) => {
            let port = crate::serve::serve(&folder?).map_err(|e| {
                log(&format!("local website failed: {e}"));
                "I couldn't start the local website."
            })?;
            let url = format!("http://127.0.0.1:{port}/{page}");
            control::open(&url)?;
            Ok(format!("Opened {url}"))
        }
        Step::VolumeSet(v) => {
            let (prev, _) = control::volume()?;
            control::set_volume(*v)?;
            undo.push(Undo::Volume(prev));
            Ok(format!("Volume {v}%"))
        }
        Step::VolumeChange(d) => {
            let (prev, _) = control::volume()?;
            let now = (i16::from(prev) + i16::from(*d)).clamp(0, 100) as u8;
            control::set_volume(now)?;
            undo.push(Undo::Volume(prev));
            Ok(format!("Volume {now}%"))
        }
        Step::Mute(m) => {
            let (_, was) = control::volume()?;
            let now = match m {
                MuteMode::On => true,
                MuteMode::Off => false,
                MuteMode::Toggle => !was,
            };
            control::set_mute(now)?;
            undo.push(Undo::Mute(was));
            Ok(if now {
                "Muted".into()
            } else {
                "Unmuted".into()
            })
        }
        Step::Open(t) => control::open(t),
        Step::Window(a) => {
            if let Some(u) = control::window(target, *a)? {
                undo.push(u);
            }
            Ok(step.describe())
        }
        Step::Media(a) => control::media(*a).map(|_| step.describe()),
        Step::TypeText(t) => control::type_text(target, t).map(|_| "Typed it".into()),
        Step::Keys(k) => control::press_keys(target, k).map(|_| format!("Pressed {k}")),
        Step::Press(name) => match uia::press(target, name) {
            Ok(uia::Pressed::Done { name, how }) => Ok(format!("{} {name}", capitalise(how))),
            Ok(uia::Pressed::NotFound { seen }) => {
                let some: Vec<String> = seen.into_iter().take(5).collect();
                Err(if some.is_empty() {
                    format!("I couldn't find “{name}” in that window.")
                } else {
                    format!(
                        "I couldn't find “{name}” in that window. I can see: {}.",
                        some.join(", ")
                    )
                })
            }
            Ok(uia::Pressed::Password) => Err("I don't press things on password fields.".into()),
            Err(e) => {
                log(&format!("press failed: {e}"));
                Err("Windows wouldn't let me press that.".into())
            }
        },
        Step::Files {
            action, new_name, ..
        } => {
            let paths: Vec<PathBuf> = files.iter().map(PathBuf::from).collect();
            let first = paths.first().ok_or("I lost track of the file.")?;
            match action {
                FileAction::Open => control::open_file(first),
                FileAction::Reveal => control::reveal(first),
                FileAction::Rename => {
                    let u = control::rename(first, new_name.as_deref().unwrap_or_default())?;
                    let text = match &u {
                        Undo::Rename { to, .. } => format!(
                            "Renamed to {}",
                            to.file_name()
                                .and_then(|n| n.to_str())
                                .unwrap_or("the new name")
                        ),
                        _ => "Renamed".into(),
                    };
                    undo.push(u);
                    Ok(text)
                }
                FileAction::Recycle => {
                    control::recycle(&paths)?;
                    Ok(format!(
                        "Moved {} to the Recycle Bin",
                        if paths.len() == 1 {
                            "1 file".to_string()
                        } else {
                            format!("{} files", paths.len())
                        }
                    ))
                }
            }
        }
        Step::Timer { seconds, label } => {
            start_timer(app, *seconds, label.clone());
            Ok(step.describe())
        }
        Step::Lock => control::lock().map(|_| "Locked the PC".into()),
        Step::Highlight => {
            crate::screen_tools::highlight(app);
            Ok("Mark it on screen".into())
        }
        Step::Guide(goal) => {
            crate::guide::begin(app, target, goal.clone());
            Ok("Showing you how".into())
        }
        Step::Heard(_) | Step::Refuse(_) => Ok(String::new()),
    }
}

fn capitalise(s: &str) -> String {
    let mut c = s.chars();
    c.next().map_or_else(String::new, |f| {
        f.to_uppercase().collect::<String>() + c.as_str()
    })
}

/// A timer outlives the command that started it: when it ends Pebble chimes and says so.
fn start_timer(app: &AppHandle, seconds: u32, label: String) {
    let app = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(u64::from(seconds)));
        crate::sfx::play(&app, Sfx::AllDone);
        pebble::react(&app, TekoEvent::Answer);
        use tauri_plugin_notification::NotificationExt;
        let body = if label.is_empty() {
            "Your timer is done.".to_string()
        } else {
            format!("Timer done: {label}")
        };
        let _ = app
            .notification()
            .builder()
            .title("Teko")
            .body(&body)
            .show();
    });
}

// ---------------------------------------------------------------- ending

/// Stops everything: the recording, the AI call, the steps still to run.
pub fn cancel(app: &AppHandle) {
    let (id, listening, did_any) = {
        let mut g = run();
        let Some(r) = g.as_mut() else { return };
        r.token.cancel();
        let listening = r.phase == Phase::Listening;
        drop(r.recorder.take());
        if let Some(tx) = r.decide.take() {
            let _ = tx.send(false);
        }
        let did_any = !r.undo.is_empty();
        r.phase = Phase::Finished;
        (r.id, listening, did_any)
    };
    let text = if did_any {
        "Stopped. What was already done stays done; you can undo it."
    } else {
        "Stopped."
    };
    crate::sfx::play(app, Sfx::Oops);
    state(
        app,
        id,
        "stopped",
        if listening { "Stopped." } else { text },
    );
    linger(app, id);
}

/// Closes the card a few seconds after a command ends, unless a new one started.
fn linger(app: &AppHandle, id: u64) {
    let app = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(LINGER);
        let still = run()
            .as_ref()
            .is_some_and(|r| r.id == id && r.phase == Phase::Finished);
        if still {
            close(&app);
        }
    });
}

pub fn close(app: &AppHandle) {
    let Some(old) = run().take() else { return };
    old.token.cancel();
    if let Some(w) = app.get_webview_window(LABEL) {
        let _ = w.hide();
    }
    let show = settings(app).show_pebble;
    let _ = app.run_on_main_thread(move || pebble::rest(show));
}

#[tauri::command]
pub fn agent_undo(app: AppHandle) {
    let (id, stack) = {
        let mut g = run();
        let Some(r) = g.as_mut() else { return };
        (r.id, std::mem::take(&mut r.undo))
    };
    let mut failed = false;
    for u in stack.iter().rev() {
        if let Err(e) = control::undo(u) {
            log(&format!("undo failed: {e}"));
            failed = true;
        }
    }
    crate::sfx::play(&app, Sfx::Undo);
    emit(
        &app,
        id,
        "agent://result",
        json!({"ok": !failed, "text": if failed { "Some of it couldn't be undone." } else { "Undone." }, "undoable": false}),
    );
    linger(&app, id);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_window_fits_the_card_and_pebble_with_room_to_spare() {
        const {
            assert!(W >= 400.0 && H >= 440.0);
        }
        const {
            assert!(PEBBLE_FROM_RIGHT < W / 2.0 && PEBBLE_FROM_BOTTOM < H / 4.0);
        }
    }

    #[test]
    fn step_names_start_with_a_capital() {
        assert_eq!(capitalise("pressed"), "Pressed");
        assert_eq!(capitalise(""), "");
    }

    #[test]
    fn a_recording_this_short_is_not_a_command() {
        const {
            assert!(MIN_WAV_BYTES > 44 + 16_000 * 2 / 10);
        }
        const {
            assert!(MIN_WAV_BYTES < 44 + 16_000 * 2);
        }
    }
}
