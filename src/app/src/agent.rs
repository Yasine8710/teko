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
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{mpsc, Arc, Mutex, OnceLock};
use std::time::Duration;
use tauri::{
    AppHandle, Emitter, Manager, PhysicalPosition, PhysicalSize, WebviewUrl, WebviewWindow,
    WebviewWindowBuilder,
};
use teko_ai::agent as ai;
use teko_ai::{CancellationToken, ProviderConfig};
use teko_core::command::{self, Call, FileAction, MuteMode, Plan, Prepared, Step};
use teko_core::dock::{menu_window, Rect};
use teko_core::endpoint::{Endpoint, Event as Heard, LIVE_EVERY_MS, LIVE_MAX};
use teko_core::life::TekoEvent;
use teko_core::sfx::Sfx;
use teko_pebble::window::work_area_at;
use teko_pebble::Mood;
use teko_win::audio::{Recorder, SAMPLE_RATE};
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
        // The level and the live words are redrawn many times a second: not worth replaying.
        if !matches!(event, "agent://level" | "agent://partial") {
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

/// Still hearing the person (or about to plan): the card may show live words.
fn hearing(id: u64) -> bool {
    run()
        .as_ref()
        .is_some_and(|r| r.id == id && matches!(r.phase, Phase::Listening | Phase::Thinking))
}

/// The Start menu's app names, sent with each command so the AI spells them the way `open`
/// finds them.
/// shortcut: read once per run of Teko, apps installed later count after a restart.
fn apps() -> &'static [String] {
    static APPS: OnceLock<Vec<String>> = OnceLock::new();
    APPS.get_or_init(|| {
        control::start_menu_shortcuts()
            .into_iter()
            .map(|(n, _)| n)
            .collect()
    })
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

/// How a finished command went, from what its card was told: Ok(what was done) or Err(why).
fn outcome(log: &[(String, Value)]) -> Result<String, String> {
    for (event, p) in log.iter().rev() {
        let text = p["text"].as_str().unwrap_or_default().to_string();
        match event.as_str() {
            "agent://result" if p["ok"].as_bool() == Some(true) => return Ok(text),
            "agent://result" => return Err(text),
            "agent://state"
                if matches!(p["state"].as_str(), Some("notice" | "refused" | "stopped")) =>
            {
                return Err(text)
            }
            _ => {}
        }
    }
    Err(teko_core::i18n::t("eng.do_failed"))
}

/// Ask (#225): runs `text` through the command system, card and question included, and waits
/// until it ends, so the Ask job goes on with the rest of the order. Never on the main thread.
pub fn run_and_wait(app: &AppHandle, text: String, target: isize) -> Result<String, String> {
    from_text(app, text, target);
    let Some(id) = run().as_ref().map(|r| r.id) else {
        return Err(teko_core::i18n::t("eng.do_failed"));
    };
    // The question waits up to 120 s for the person; a step can take a few more.
    let start = std::time::Instant::now();
    let until = start + Duration::from_secs(180);
    // Why a command part ended: the last event and state, never its words (they hold the order).
    let ended = |why: &str| {
        log(&format!(
            "agent: command part {why} after {} ms",
            start.elapsed().as_millis()
        ))
    };
    while std::time::Instant::now() < until {
        match run().as_ref() {
            Some(r) if r.id == id && r.phase == Phase::Finished => {
                let last = r.log.iter().rev().find(|(e, _)| e != "agent://partial");
                ended(&last.map_or("ended with no event".into(), |(e, p)| {
                    format!(
                        "ended on {e} {}",
                        p["state"]
                            .as_str()
                            .or(p["ok"].as_bool().map(|b| if b { "ok" } else { "failed" }))
                            .unwrap_or("")
                    )
                }));
                return outcome(&r.log);
            }
            Some(r) if r.id == id => {}
            _ => {
                ended("replaced by another run");
                return Err(teko_core::i18n::t("eng.do_failed"));
            }
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    ended("timed out");
    cancel(app);
    Err(teko_core::i18n::t("eng.do_failed"))
}

fn next_id() -> u64 {
    let mut n = NEXT.lock().unwrap_or_else(|e| e.into_inner());
    *n += 1;
    *n
}

/// A job typed in Ask ("export this as a PDF for me", "show me where dark mode is"): the same
/// card, plan and steps as the voice command, planned from the typed words, for the window
/// `target` the person was using when they opened the menu. Any provider can plan from words.
pub fn from_text(app: &AppHandle, text: String, target: isize) {
    // Read the window while the AI plans: a Do it for me that follows starts sooner.
    crate::guide::prefetch(target, true);
    let s = settings(app);
    let id = next_id();
    let landed = pebble::summon(Mood::Thinking);
    let pebble_rect = bubble::anchor_or_cursor(landed);
    *run() = Some(Run {
        id,
        token: CancellationToken::new(),
        target,
        phase: Phase::Thinking,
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
        return notice(app, id, &teko_core::i18n::t("eng.commands_off"), Sfx::Oops);
    }
    if bubble::ai_config(&s).is_err() {
        return notice(app, id, &teko_core::i18n::t("eng.need_key"), Sfx::Oops);
    }
    state(app, id, "thinking", "");
    pebble::mood(Mood::Thinking);
    pebble::react(app, TekoEvent::Thinking);
    let app = app.clone();
    tauri::async_runtime::spawn(
        async move { plan_and_run(&app, id, Vec::new(), Some(text)).await },
    );
}

fn start(app: &AppHandle) {
    let s = settings(app);
    let id = next_id();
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
            &teko_core::i18n::t("eng.voice_commands_off"),
            Sfx::Oops,
        );
    }
    // Other providers cannot hear: they plan from the words the engine on this PC wrote down.
    if s.provider != "gemini" && s.voice_input != "local" {
        return notice(
            app,
            id,
            &teko_core::i18n::t("eng.voice_needs_gemini"),
            Sfx::Oops,
        );
    }
    let cfg = match bubble::ai_config(&s) {
        Ok(c) => c,
        Err(code) => {
            let msg = if code == "no_key" {
                &teko_core::i18n::t("eng.need_gemini_key")
            } else {
                &teko_core::i18n::t("eng.key_unreadable")
            };
            return notice(app, id, msg, Sfx::Oops);
        }
    };
    // Read the app names while the person speaks, so planning does not wait for them.
    std::thread::spawn(|| {
        apps();
    });
    let device = (!s.mic.is_empty()).then(|| s.mic.clone());
    let started = Recorder::start_with(device.clone(), level_callback(app, id, cfg.clone()))
        .or_else(|e| match (&device, &e) {
            (Some(_), teko_win::audio::AudioError::NoMicrophone) => {
                Recorder::start_with(None, level_callback(app, id, cfg.clone()))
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
                _ => teko_core::i18n::t("eng.mic_open_failed"),
            };
            notice(app, id, &said, Sfx::Oops);
        }
    }
}

/// Called about 20 times a second with the microphone level and the audio so far: moves the
/// ring, keeps the live words coming, and says when the person has finished talking.
fn level_callback(
    app: &AppHandle,
    id: u64,
    cfg: ProviderConfig,
) -> impl FnMut(f32, &[i16]) + Send + 'static {
    let a = app.clone();
    let mut endpoint = Endpoint::new();
    let (mut spoke, mut sent) = (false, 0usize);
    let live = Arc::new(Live::default());
    // Live words come from Gemini hearing the audio so far; the local engine writes them at the end.
    let live_on = cfg.provider == teko_ai::Provider::Gemini && settings(app).voice_input != "local";
    let every = (LIVE_EVERY_MS * SAMPLE_RATE / 1000) as usize;
    move |level: f32, samples: &[i16]| {
        emit(&a, id, "agent://level", json!({"v": level}));
        let heard = endpoint.push(level);
        spoke |= heard == Heard::Speaking;
        // A few live requests overlap, each on everything said so far.
        // A clip under two steps is too little to guess a word from.
        if live_on
            && spoke
            && samples.len() >= sent.max(every) + every
            && live.waiting.load(Ordering::Acquire) < LIVE_MAX
        {
            sent = samples.len();
            live.waiting.fetch_add(1, Ordering::AcqRel);
            let wav = teko_win::audio::wav(samples, SAMPLE_RATE);
            live_words(&a, id, &cfg, wav, sent, live.clone());
        }
        let done = match heard {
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

/// The live requests of one command.
#[derive(Default)]
struct Live {
    /// Requests not answered yet.
    waiting: AtomicUsize,
    /// How much audio (in samples) the words on the card cover.
    shown: AtomicUsize,
}

/// The words in the first `upto` samples, typed onto the card while the person speaks
/// (`agent://partial`). An answer about less audio than the card already shows came back late
/// and is dropped. Only for the eye: the plan is made from the recording itself.
fn live_words(
    app: &AppHandle,
    id: u64,
    cfg: &ProviderConfig,
    wav: Vec<u8>,
    upto: usize,
    live: Arc<Live>,
) {
    let Some(token) = run()
        .as_ref()
        .filter(|r| r.id == id)
        .map(|r| r.token.clone())
    else {
        live.waiting.fetch_sub(1, Ordering::AcqRel);
        return;
    };
    let (app, cfg) = (app.clone(), cfg.clone());
    tauri::async_runtime::spawn(async move {
        let (a, l) = (app.clone(), live.clone());
        let r = ai::words(&cfg, &wav, &token, move |words| {
            if !words.is_empty() && hearing(id) && l.shown.fetch_max(upto, Ordering::AcqRel) <= upto
            {
                emit(&a, id, "agent://partial", json!({"text": words}));
            }
        })
        .await;
        match r {
            Ok(_) | Err(teko_ai::AiError::Cancelled) => {}
            Err(e) => log(&format!("live words failed: {e:?}")),
        }
        live.waiting.fetch_sub(1, Ordering::AcqRel);
    });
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
                &teko_core::i18n::t("eng.mic_silent")
            } else {
                &teko_core::i18n::t("eng.heard_nothing")
            };
            return notice(app, id, said, Sfx::Oops);
        }
    };
    state(app, id, "thinking", "");
    pebble::mood(Mood::Thinking);
    pebble::react(app, TekoEvent::Thinking);
    let app = app.clone();
    tauri::async_runtime::spawn(async move { plan_and_run(&app, id, wav, None).await });
}

fn to_calls(calls: Vec<ai::FunctionCall>) -> Vec<Call> {
    calls
        .into_iter()
        .map(|c| Call {
            name: c.name,
            args: c.args,
        })
        .collect()
}

fn plain_error(e: &teko_ai::AiError, lang: &str) -> String {
    e.user_message(lang)
}

/// Plans from the recorded `wav`, or from `typed` words (Ask) when there are some.
async fn plan_and_run(app: &AppHandle, id: u64, wav: Vec<u8>, typed: Option<String>) {
    let s = settings(app);
    let Ok(cfg) = bubble::ai_config(&s) else {
        return notice(
            app,
            id,
            &teko_core::i18n::t("eng.need_gemini_key"),
            Sfx::Oops,
        );
    };
    let token = match run().as_ref().filter(|r| r.id == id) {
        Some(r) => r.token.clone(),
        None => return,
    };
    // The window in front and the app names help the AI hear names right.
    let target = run().as_ref().map_or(0, |r| r.target);
    let ctx = tauri::async_runtime::spawn_blocking(move || (control::context(target), apps()))
        .await
        .ok();
    let note = ctx
        .map(|(c, a)| command::context_note(&c, &s.ui_lang, a))
        .unwrap_or_default();
    let local = s.voice_input == "local" || typed.is_some();
    let heard = if local {
        Err(teko_ai::AiError::Quota) // not asked: go straight to the words below
    } else {
        ai::plan(
            &cfg,
            command::SYSTEM,
            &command::declarations(),
            ai::Input::Audio(&wav, &note),
            &token,
        )
        .await
    };
    let calls = match heard {
        Ok(c) => c,
        Err(teko_ai::AiError::Cancelled) => return,
        // The engine on this PC writes the words down, and any provider plans from them (#77, #84).
        Err(teko_ai::AiError::Busy | teko_ai::AiError::Quota)
            if local || crate::local_voice::ready() =>
        {
            let words = match typed {
                Some(t) => t,
                None => match crate::voice::local_words(&wav, &s.ui_lang).await {
                    Ok(w) => w,
                    Err(m) if m == "no_speech" => {
                        return notice(
                            app,
                            id,
                            &teko_core::i18n::t("eng.heard_nothing_short"),
                            Sfx::Oops,
                        )
                    }
                    Err(m) => return notice(app, id, &m, Sfx::Oops),
                },
            };
            emit(app, id, "agent://partial", json!({ "text": words }));
            match ai::plan(
                &cfg,
                command::SYSTEM,
                &command::declarations(),
                ai::Input::Text(&format!(
                    "{words}

{note}"
                )),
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
            }
        }
        Err(e) => {
            log(&format!("command planning failed: {e:?}"));
            return notice(app, id, &plain_error(&e, &s.ui_lang), Sfx::Oops);
        }
    };
    let mut calls = to_calls(calls);
    let plan = match Plan::from_calls(&calls) {
        Ok(p) => Some(p),
        Err(e) => {
            log(&format!("command plan rejected: {e:?}"));
            // One more try from the words that were heard, told what was wrong, on the
            // stronger model (a typed plan takes well under a second).
            let heard = calls
                .iter()
                .find(|c| c.name == "heard")
                .and_then(|c| c.args["text"].as_str())
                .unwrap_or("")
                .to_string();
            if heard.trim().is_empty() {
                None
            } else {
                let mut strong = cfg.clone();
                if strong.provider == teko_ai::Provider::Gemini {
                    strong.model = "gemini-flash-latest".into();
                }
                let again = format!(
                    "{heard}\n\n{note}\n\n(The last answer was not usable: {e:?}. Answer again.)"
                );
                match ai::plan(
                    &strong,
                    command::SYSTEM,
                    &command::declarations(),
                    ai::Input::Text(&again),
                    &token,
                )
                .await
                {
                    Ok(c) => {
                        calls = to_calls(c);
                        Plan::from_calls(&calls).ok()
                    }
                    Err(_) => None,
                }
            }
        }
    };
    if !current(id) {
        return;
    }
    let Some(plan) = plan else {
        return notice(
            app,
            id,
            &teko_core::i18n::t("eng.not_understood"),
            Sfx::Oops,
        );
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
        Err(_) => return notice(app, id, &teko_core::i18n::t("eng.check_failed"), Sfx::Oops),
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
        return notice(app, id, &teko_core::i18n::t("eng.do_failed"), Sfx::Oops);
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
                teko_core::i18n::t("eng.nothing_changed")
            } else {
                teko_core::i18n::tf(
                    "eng.already_done",
                    &[("list", &done.join(", ").to_lowercase())],
                )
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
    let folder = work
        .folder
        .clone()
        .ok_or_else(|| teko_core::i18n::t("eng.lost_folder"));
    match step {
        Step::Folder { place, name } => {
            let (dir, made) = control::make_folder(*place, name)?;
            undo.extend(made);
            work.folder = Some(dir);
            Ok(teko_core::i18n::tf("eng.made_folder", &[("name", name)]))
        }
        Step::WriteFile { name, content } => {
            let dir = folder?;
            let again = work.written.contains(&dir.join(name));
            let (path, made) = control::write_file(&dir, name, content, again)?;
            // Written again by this command: the newest bytes are what Undo checks.
            undo.retain(|u| !matches!(u, Undo::RemoveFile { path: p, .. } if *p == path));
            undo.extend(made);
            if !again {
                work.written.push(path);
            }
            Ok(format!("Wrote {name}"))
        }
        Step::OpenFolder(opener) => control::open_folder_in(&folder?, *opener),
        Step::Serve(page) => {
            let dir = folder?;
            let (port, started) = crate::serve::serve(&dir).map_err(|e| {
                log(&format!("local website failed: {e}"));
                teko_core::i18n::t("eng.site_failed")
            })?;
            if started {
                undo.push(Undo::StopServer(dir));
            }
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
                    teko_core::i18n::tf("eng.press_not_found", &[("name", name)])
                } else {
                    teko_core::i18n::tf(
                        "eng.press_not_found_see",
                        &[("name", name), ("list", &some.join(", "))],
                    )
                })
            }
            Ok(uia::Pressed::Password) => Err(teko_core::i18n::t("eng.password_field")),
            Err(e) => {
                log(&format!("press failed: {e}"));
                Err(teko_core::i18n::t("eng.press_denied"))
            }
        },
        Step::Files {
            action, new_name, ..
        } => {
            let paths: Vec<PathBuf> = files.iter().map(PathBuf::from).collect();
            let first = paths.first().ok_or(&teko_core::i18n::t("eng.lost_file"))?;
            match action {
                FileAction::Open => control::open_file(first),
                FileAction::Reveal => control::reveal(first),
                FileAction::Rename => {
                    let u = control::rename(first, new_name.as_deref().unwrap_or_default())?;
                    let text = match &u {
                        Undo::Rename { to, .. } => teko_core::i18n::tf(
                            "eng.renamed",
                            &[(
                                "name",
                                to.file_name().and_then(|n| n.to_str()).unwrap_or(""),
                            )],
                        ),
                        _ => teko_core::i18n::t("eng.renamed_plain"),
                    };
                    undo.push(u);
                    Ok(text)
                }
                FileAction::Recycle => {
                    control::recycle(&paths)?;
                    let what = if paths.len() == 1 {
                        teko_core::i18n::t("eng.one_file")
                    } else {
                        teko_core::i18n::tf("eng.n_files", &[("count", &paths.len().to_string())])
                    };
                    Ok(teko_core::i18n::tf("eng.recycled", &[("name", &what)]))
                }
            }
        }
        Step::Timer { seconds, label } => {
            start_timer(app, *seconds, label.clone());
            Ok(step.describe())
        }
        Step::Lock => control::lock().map(|_| teko_core::i18n::t("eng.locked")),
        Step::Focus(Some(m)) => crate::focus::start(app, *m),
        Step::Focus(None) => crate::focus::stop(app),
        Step::Routine {
            action,
            name,
            at,
            daily,
        } => crate::routine::step(app, *action, name, at.as_deref(), *daily),
        Step::Meeting(true) => crate::meeting::start(app),
        Step::Meeting(false) => crate::meeting::stop(),
        Step::Remind {
            text,
            at,
            minutes,
            app: program,
        } => crate::remind::add(app, text, at.as_deref(), *minutes, program.as_deref()),
        Step::Guide { goal, teko } => {
            let mode = teko.then_some(teko_core::guide::Mode::Teko);
            crate::guide::begin(app, target, goal.clone(), mode);
            Ok(teko_core::i18n::t("eng.showing_how"))
        }
        Step::Question(q) => {
            crate::guide::begin_free(app, target, q.clone(), 0);
            Ok(String::new())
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
            teko_core::i18n::t("eng.timer_done")
        } else {
            teko_core::i18n::tf("eng.timer_done_label", &[("label", &label)])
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
    let mut kept: Vec<String> = Vec::new();
    for u in stack.iter().rev() {
        if let Undo::StopServer(root) = u {
            crate::serve::stop(root);
            continue;
        }
        if let Err(e) = control::undo(u) {
            log("undo step failed");
            failed = true;
            kept.push(e);
        }
    }
    crate::sfx::play(&app, Sfx::Undo);
    emit(
        &app,
        id,
        "agent://result",
        json!({"ok": !failed, "text": if failed { teko_core::i18n::tf("eng.undone_except", &[("list", &kept.join(" "))]) } else { teko_core::i18n::t("eng.undone") }, "undoable": false}),
    );
    linger(&app, id);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_finished_command_says_how_it_went_from_what_its_card_was_told() {
        let ev = |e: &str, v: Value| (e.to_string(), v);
        let ok = vec![
            ev("agent://state", json!({"state": "working", "text": ""})),
            ev(
                "agent://step",
                json!({"i": 0, "state": "done", "how": "Volume 30%"}),
            ),
            ev(
                "agent://result",
                json!({"ok": true, "text": "Volume 30%", "undoable": false}),
            ),
        ];
        assert_eq!(outcome(&ok), Ok("Volume 30%".to_string()));
        let failed = vec![ev(
            "agent://result",
            json!({"ok": false, "text": "No such file. Nothing was changed.", "undoable": false}),
        )];
        assert_eq!(
            outcome(&failed),
            Err("No such file. Nothing was changed.".to_string())
        );
        for state in ["notice", "refused", "stopped"] {
            let log = vec![ev("agent://state", json!({"state": state, "text": "why"}))];
            assert_eq!(outcome(&log), Err("why".to_string()), "{state}");
        }
        assert!(outcome(&[]).is_err());
    }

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
