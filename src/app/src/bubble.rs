//! The bubble window beside Pebble: created once, then shown, hidden and reused.

use crate::{log, pebble, State};
use serde::Serialize;
use std::sync::Mutex;
use tauri::{
    AppHandle, Emitter, Manager, PhysicalPosition, PhysicalSize, WebviewUrl, WebviewWindow,
    WebviewWindowBuilder, WindowEvent,
};
use teko_ai::{
    stream_resilient, AiError, CancellationToken, ChatRequest, Message, Part, Provider,
    ProviderConfig, Role,
};
use teko_core::actions::{self, tidy, Action, Kind, PromptOpts, Resolved};
use teko_core::diff::{word_diff, Seg};
use teko_core::dock::{bubble_origin, Rect};
use teko_core::settings::Settings;
use teko_pebble::window::{cursor_pos, work_area_at};
use teko_pebble::Mood;
use teko_win::{keys, CaptureError, Captured, PasteError};

const LABEL: &str = "bubble";

/// What the bubble shows when it opens. `notice` is an i18n key suffix (`err.<notice>`).
#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub struct Open {
    pub lang: String,
    /// "text" with a selection, "ask" without one.
    pub mode: &'static str,
    pub selection: String,
    pub notice: Option<&'static str>,
    /// Set when the question was spoken: the id of the transcription the bubble is waiting for.
    pub voice: Option<u64>,
    /// The actions to offer for this selection, best fit first; the first few are chips.
    pub actions: Vec<ActionView>,
    /// The ring offers Finder.
    pub finder: bool,
    /// Seconds of quiet after an answer before the bubble closes itself; 0 never.
    pub auto_close: u32,
    /// "selection" (text from another app), "screen" (text read from a picked area) or "ask".
    pub source: &'static str,
    /// A small picture of the picked area, shown so the person sees what "Ask about the picture"
    /// would send. The full picture stays in the session until they ask.
    pub shot: Option<String>,
    /// "ring" or "dial": how the choice menu is laid out (Settings > Kumo).
    pub menu_style: &'static str,
}

fn menu_style_name(s: &Settings) -> &'static str {
    if s.menu_is_dial() {
        "dial"
    } else {
        "ring"
    }
}

/// Finder is in the ring only once the feature itself exists.
pub(crate) const FINDER_READY: bool = true;

impl Open {
    /// The Ask bubble with no selection: it says `notice`, or waits for the transcription `voice`.
    pub(crate) fn ask(s: &Settings, notice: Option<&'static str>, voice: Option<u64>) -> Self {
        Open {
            lang: s.ui_lang.clone(),
            mode: "ask",
            selection: String::new(),
            notice,
            voice,
            actions: action_views(s, ""),
            finder: FINDER_READY,
            auto_close: s.auto_close_secs,
            source: "ask",
            shot: None,
            menu_style: menu_style_name(s),
        }
    }

    /// The bubble for text read from a picked screen area. No text: the picture alone, with a
    /// notice saying why.
    pub(crate) fn screen(
        s: &Settings,
        text: &str,
        shot: String,
        notice: Option<&'static str>,
    ) -> Self {
        let has_text = !text.trim().is_empty();
        Open {
            mode: if has_text { "text" } else { "ask" },
            actions: action_views(s, text),
            selection: text.to_string(),
            source: "screen",
            shot: Some(shot),
            ..Open::ask(s, notice, None)
        }
    }
}

/// One action as the bubble needs it.
#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub struct ActionView {
    pub id: String,
    /// The user's name for it; None means the translated built-in name (`action.<id>`).
    pub label: Option<String>,
    pub key: String,
    pub kind: Kind,
    /// A chip; the rest wait under More.
    pub primary: bool,
    /// Custom actions may run without the AI (#258, #259).
    pub does: actions::Does,
    /// One of `actions::ICONS`, or a built-in id (#260).
    pub icon: String,
}

/// The actions for `selection`: the user's list, ordered by what was selected.
pub(crate) fn action_views(s: &Settings, selection: &str) -> Vec<ActionView> {
    let mut list = actions::resolve(&s.actions);
    // The program in front: actions bound to it (Settings > Actions) come first.
    let exe = teko_win::foreground::process_name(teko_win::foreground::get()).unwrap_or_default();
    actions::order_for(&mut list, actions::classify(selection), &exe);
    list.into_iter()
        .enumerate()
        .map(|(i, a)| ActionView {
            primary: i < actions::PRIMARY,
            key: a.key.to_string(),
            label: a.name,
            kind: a.kind,
            does: a.does,
            icon: a.icon,
            id: a.id,
        })
        .collect()
}

pub(crate) struct Session {
    pub open: Open,
    /// The window the selection came from: Replace pastes there.
    pub hwnd: isize,
    /// Where Pebble landed; the bubble sits beside it.
    pub pebble: Rect,
    /// Set while the bubble is hidden for a paste, so losing focus does not close the session.
    pub replacing: bool,
    /// The UI's id for the current answer; older streams are dropped.
    pub run: u64,
    pub cancel: Option<CancellationToken>,
    /// What Replace pastes (the answer with the selection's edge whitespace).
    pub answer: Option<String>,
    /// The finished exchanges so far (what the user asked, what Teko answered): context for a
    /// follow-up and the content of Continue in chat.
    pub history: Vec<(String, String)>,
    /// The picked screen area as a PNG, sent to the provider only by "Ask about the picture".
    pub picture: Option<Vec<u8>>,
}

pub(crate) static SESSION: Mutex<Option<Session>> = Mutex::new(None);

pub(crate) fn session() -> std::sync::MutexGuard<'static, Option<Session>> {
    SESSION.lock().unwrap_or_else(|e| e.into_inner())
}

fn window(app: &AppHandle) -> tauri::Result<WebviewWindow> {
    if let Some(w) = app.get_webview_window(LABEL) {
        return Ok(w);
    }
    // Same app data dir as every other window: one WebView2 environment (Orbit lesson 6).
    let w = crate::lock::locked(WebviewWindowBuilder::new(
        app,
        LABEL,
        WebviewUrl::App("bubble.html".into()),
    ))
    .title("Teko")
    .transparent(true)
    .decorations(false)
    .always_on_top(true)
    .skip_taskbar(true)
    .shadow(false)
    .resizable(false)
    .visible(false)
    .inner_size(400.0, 200.0)
    .build()?;
    let app2 = app.clone();
    w.on_window_event(move |e| {
        if let WindowEvent::Focused(false) = e {
            let replacing = session().as_ref().is_some_and(|s| s.replacing);
            if !replacing {
                close(&app2); // click-away
            }
        }
    });
    Ok(w)
}

/// A spoken request pointed at the selection: the voice bubble now has it. The Open to show, or None
/// when that bubble is gone or belongs to another request.
pub(crate) fn attach_selection(app: &AppHandle, voice: u64, selection: String) -> Option<Open> {
    let s = settings(app);
    let mut g = session();
    let x = g.as_mut().filter(|x| x.open.voice == Some(voice))?;
    x.open.actions = action_views(&s, &selection);
    x.open.selection = selection;
    x.open.mode = "text";
    x.open.source = "selection";
    Some(x.open.clone())
}

/// Opens (or re-opens) the bubble beside `pebble` and gives it the keyboard.
pub fn show(app: &AppHandle, open: Open, hwnd: isize, pebble: Rect) {
    *session() = Some(Session {
        open: open.clone(),
        hwnd,
        pebble,
        replacing: false,
        run: 0,
        cancel: None,
        answer: None,
        history: Vec::new(),
        picture: None,
    });
    let w = match window(app) {
        Ok(w) => w,
        Err(e) => return log(&format!("bubble window failed: {e}")),
    };
    // A fresh window asks for its state on load; a loaded one gets this event.
    let _ = app.emit_to(LABEL, "bubble://open", &open);
    if let Ok(size) = w.inner_size() {
        place(&w, size.width as f64, size.height as f64, 1.0);
    }
    let _ = w.show();
    let _ = w.set_focus();
    // Ask with nothing selected may become a job for Teko: read the window behind and open the
    // AI connection while the person types.
    if open.mode == "ask" && open.source == "selection" && hwnd != 0 {
        crate::guide::prefetch(hwnd, false);
        crate::guide::warm(app);
    }
}

/// Moves and sizes the window. `w`/`h` are in units of `unit` physical pixels.
fn place(win: &WebviewWindow, w: f64, h: f64, unit: f64) -> (bool, bool) {
    let Some(p) = session().as_ref().map(|s| s.pebble) else {
        return (false, false);
    };
    let (pw, ph) = ((w * unit).round() as i32, (h * unit).round() as i32);
    let work = work_area_at((p.left + p.right) / 2, (p.top + p.bottom) / 2);
    let (x, y, fx, fy) = bubble_origin(p, pw, ph, 0, work);
    let _ = win.set_size(PhysicalSize::new(pw as u32, ph as u32));
    let _ = win.set_position(PhysicalPosition::new(x, y));
    (fx, fy)
}

/// Hides the bubble and sends Pebble home.
pub fn close(app: &AppHandle) {
    close_with(app, true);
}

/// `fold` plays the closing sound; callers that make a sound of their own (Replace) pass false.
pub fn close_with(app: &AppHandle, fold: bool) {
    let Some(old) = session().take() else {
        return;
    };
    if fold {
        crate::sfx::play(app, teko_core::sfx::Sfx::Fold);
    }
    crate::read_aloud::stop_speech(app.clone());
    if let Some(c) = old.cancel {
        c.cancel(); // stop streaming: nobody will see it
    }
    if let Some(w) = app.get_webview_window(LABEL) {
        let _ = w.hide();
    }
    let show = app
        .try_state::<State>()
        .is_none_or(|s| s.0.lock().unwrap_or_else(|e| e.into_inner()).show_pebble);
    let _ = app.run_on_main_thread(move || pebble::rest(show));
}

#[derive(Serialize)]
pub struct Placement {
    flip_x: bool,
    flip_y: bool,
}

#[tauri::command]
pub fn bubble_state() -> Option<Open> {
    session().as_ref().map(|s| s.open.clone())
}

/// The page measured itself (CSS pixels); fit the window and keep it beside Pebble.
#[tauri::command]
pub fn bubble_resize(app: AppHandle, w: f64, h: f64) -> Placement {
    let Some(win) = app.get_webview_window(LABEL) else {
        return Placement {
            flip_x: false,
            flip_y: false,
        };
    };
    let scale = win.scale_factor().unwrap_or(1.0);
    let (flip_x, flip_y) = place(&win, w.clamp(1.0, 4000.0), h.clamp(1.0, 4000.0), scale);
    Placement { flip_x, flip_y }
}

/// Room around Pebble before the screen ends, in CSS pixels: how big a menu can be on each side.
#[derive(Serialize)]
pub struct MenuRoom {
    left: f64,
    right: f64,
    up: f64,
    down: f64,
    /// Half of Pebble's width: the menu keeps clear of it.
    half: f64,
}

#[derive(Serialize)]
pub struct MenuAnchor {
    x: f64,
    y: f64,
}

fn pebble_centre() -> Option<(i32, i32)> {
    session().as_ref().map(|s| {
        (
            (s.pebble.left + s.pebble.right) / 2,
            (s.pebble.top + s.pebble.bottom) / 2,
        )
    })
}

#[tauri::command]
pub fn bubble_menu_room(app: AppHandle) -> Option<MenuRoom> {
    let win = app.get_webview_window(LABEL)?;
    let scale = win.scale_factor().unwrap_or(1.0);
    let c = pebble_centre()?;
    let [left, right, up, down] = teko_core::dock::menu_room(c, work_area_at(c.0, c.1));
    let css = |v: i32| f64::from(v) / scale;
    Some(MenuRoom {
        left: css(left),
        right: css(right),
        up: css(up),
        down: css(down),
        half: session()
            .as_ref()
            .map_or(32.0, |s| css((s.pebble.right - s.pebble.left) / 2)),
    })
}

/// Sizes the window to the menu (`need` is the CSS pixels wanted left, right, up and down of
/// Pebble) and says where Pebble's centre sits inside it.
#[tauri::command]
pub fn bubble_menu_place(app: AppHandle, need: [f64; 4]) -> Option<MenuAnchor> {
    let win = app.get_webview_window(LABEL)?;
    let scale = win.scale_factor().unwrap_or(1.0);
    let c = pebble_centre()?;
    let px = |v: f64| (v.clamp(0.0, 2000.0) * scale).round() as i32;
    let (rect, anchor) = teko_core::dock::menu_window(
        c,
        [px(need[0]), px(need[1]), px(need[2]), px(need[3])],
        work_area_at(c.0, c.1),
    );
    let _ = win.set_size(PhysicalSize::new(
        (rect.right - rect.left) as u32,
        (rect.bottom - rect.top) as u32,
    ));
    let _ = win.set_position(PhysicalPosition::new(rect.left, rect.top));
    Some(MenuAnchor {
        x: f64::from(anchor.0) / scale,
        y: f64::from(anchor.1) / scale,
    })
}

#[tauri::command]
pub fn bubble_close(app: AppHandle) {
    close(&app);
}

#[tauri::command]
pub fn copy_text(app: AppHandle, text: String, html: Option<String>) -> Result<(), String> {
    match &html {
        Some(h) => teko_win::clipboard::set_text_html(&text, h),
        None => teko_win::clipboard::set_text(&text),
    }
    .map_err(|e| {
        log(&format!("copy failed: {e:?}"));
        teko_core::i18n::t("eng.copy_failed")
    })?;
    crate::sfx::play(&app, teko_core::sfx::Sfx::Copy);
    pebble::react(&app, teko_core::life::TekoEvent::Copied);
    Ok(())
}

/// shortcut: the settings window does not exist yet (later issue); this only logs.
#[tauri::command]
pub fn open_settings(app: AppHandle) {
    close(&app);
    crate::lock::off_callback(move || crate::settings_win::open(&app));
}

fn settings(app: &AppHandle) -> teko_core::settings::Settings {
    app.try_state::<State>()
        .map(|s| s.0.lock().unwrap_or_else(|e| e.into_inner()).clone())
        .unwrap_or_default()
}

pub(crate) fn provider(name: &str) -> Option<Provider> {
    Some(match name {
        "gemini" => Provider::Gemini,
        "anthropic" => Provider::Anthropic,
        "openai" => Provider::OpenAI,
        "ollama" => Provider::Ollama,
        "compatible" => Provider::Compatible,
        _ => return None,
    })
}

/// The environment variable a developer can set instead of saving a key.
pub(crate) fn env_key_name(provider: &str) -> Option<&'static str> {
    match provider {
        "gemini" => Some("GEMINI_API_KEY"),
        "anthropic" => Some("ANTHROPIC_API_KEY"),
        "openai" => Some("OPENAI_API_KEY"),
        _ => None,
    }
}

/// The saved key, else the provider's environment variable (for developers; never saved).
/// Err means Credential Manager failed (logged).
fn key_for(name: &str) -> Result<Option<String>, ()> {
    let saved = keys::get(keys::SERVICE, name)
        .map_err(|e| log(&format!("credential read failed: {e:?}")))?;
    Ok(saved.or_else(|| {
        env_key_name(name)
            .and_then(|v| std::env::var(v).ok())
            .map(|k| k.trim().to_string())
            .filter(|k| !k.is_empty())
    }))
}

/// Ollama and an OpenAI-compatible server (#240) run without a key.
pub(crate) fn keyless(name: &str) -> bool {
    matches!(name, "ollama" | "compatible")
}

pub(crate) fn needs_key(name: &str) -> bool {
    !keyless(name) && !matches!(key_for(name), Ok(Some(_)))
}

/// The provider's config with the key and, for the OpenAI-compatible server, its address.
pub(crate) fn config_for(p: Provider, key: Option<String>, s: &Settings) -> ProviderConfig {
    ProviderConfig {
        base_url: (p == Provider::Compatible)
            .then(|| s.compatible_url.trim().to_string())
            .filter(|u| !u.is_empty()),
        ..ProviderConfig::new(p, key)
    }
}

/// The tap result: a selection opens the action bubble, anything else the Ask box.
pub fn open_from_capture(app: &AppHandle, res: Result<Captured, CaptureError>) {
    let s = settings(app);
    let (selection, hwnd, mut notice) = match res {
        Ok(c) => (c.text, c.hwnd, None),
        Err(CaptureError::Elevated) => (String::new(), 0, Some("elevated")),
        Err(e) => {
            log(&format!("capture failed: {e:?}"));
            (String::new(), 0, Some("capture"))
        }
    };
    let text = !selection.trim().is_empty();
    if notice.is_none() && needs_key(&s.provider) {
        notice = Some("no_key");
    }
    crate::sfx::play(app, teko_core::sfx::Sfx::Fly);
    let landed = pebble::summon(if text { Mood::Thinking } else { Mood::Idle });
    let anchor = landed.unwrap_or_else(|| {
        let (x, y) = cursor_pos();
        Rect {
            left: x,
            top: y,
            right: x,
            bottom: y,
        }
    });
    let open = Open {
        lang: s.ui_lang.clone(),
        mode: if text { "text" } else { "ask" },
        actions: action_views(&s, &selection),
        finder: FINDER_READY,
        selection,
        notice,
        voice: None,
        auto_close: s.auto_close_secs,
        source: "selection",
        shot: None,
        menu_style: menu_style_name(&s),
    };
    show(app, open, hwnd, anchor);
}

/// Where Pebble landed, or the cursor when it did not.
pub(crate) fn anchor_or_cursor(landed: Option<Rect>) -> Rect {
    landed.unwrap_or_else(|| {
        let (x, y) = cursor_pos();
        Rect {
            left: x,
            top: y,
            right: x,
            bottom: y,
        }
    })
}

/// Keeps the picked area's picture with the open bubble.
pub fn set_picture(png: Vec<u8>) {
    if let Some(x) = session().as_mut() {
        x.picture = Some(png);
    }
}

pub fn is_open() -> bool {
    session().is_some()
}

fn set_mood(app: &AppHandle, m: Mood) {
    let _ = app.run_on_main_thread(move || pebble::mood(m));
}

#[derive(Clone, Serialize)]
pub(crate) struct Memories<'a> {
    pub id: u64,
    pub items: &'a [String],
}

#[derive(Clone, Serialize)]
pub(crate) struct Delta<'a> {
    pub id: u64,
    pub text: &'a str,
}

#[derive(Clone, Serialize)]
pub(crate) struct Done {
    pub id: u64,
    pub text: String,
    pub diff: Option<Vec<Seg>>,
    /// The model that answered when the first one was busy; None when all went as asked.
    pub note: Option<String>,
}

#[derive(Clone, Serialize)]
pub(crate) struct Failed {
    pub id: u64,
    pub message: String,
}

pub(crate) fn ai_request(system: String, user: String) -> ChatRequest {
    ChatRequest {
        system: Some(system),
        messages: vec![Message {
            role: Role::User,
            content: vec![Part::Text(user)],
        }],
    }
}

/// The settings as one action sees them: its own provider and model when it has them. A model
/// belongs to its provider, so a different provider without a model uses that provider's default.
fn settings_for(s: &Settings, def: Option<&Resolved>) -> Settings {
    let mut s = s.clone();
    if let Some(d) = def {
        if let Some(p) = d.provider.as_deref().filter(|p| *p != s.provider) {
            s.provider = p.to_string();
            s.model.clear();
        }
        if let Some(m) = &d.model {
            s.model = m.clone();
        }
    }
    s
}

pub(crate) fn prompt_opts(s: &Settings) -> PromptOpts {
    PromptOpts {
        tone: actions::Tone::parse(&s.rewrite_tone),
        translate_target: s.translate_target.clone(),
    }
}

/// The provider, saved key and chosen model from the settings. Err is a UI code: no_key or generic.
pub(crate) fn ai_config(s: &teko_core::settings::Settings) -> Result<ProviderConfig, &'static str> {
    let Some(prov) = provider(&s.provider) else {
        log(&format!("unknown provider in settings: {}", s.provider));
        return Err("generic");
    };
    let key = key_for(&s.provider).map_err(|_| "generic")?;
    if key.is_none() && !keyless(&s.provider) {
        return Err("no_key");
    }
    let mut cfg = config_for(prov, key, s);
    if !s.model.trim().is_empty() {
        cfg.model = s.model.trim().to_string();
    }
    // Keys are read once here, so the order only lists providers whose key exists.
    let mut keys = std::collections::HashMap::new();
    for name in s.fallback_providers(|n| {
        let k = key_for(n).ok().flatten();
        let has = k.is_some();
        keys.insert(n.to_string(), k);
        has
    }) {
        if let Some(p) = provider(name) {
            cfg.fallbacks
                .push(ProviderConfig::new(p, keys.remove(name).flatten()));
        }
    }
    Ok(cfg)
}

/// Ask (Free) ended. `reply`: the bubble run that started it (0: none). An answer shows in the
/// hidden card as if it had streamed, and a follow-up can go on from it; anything else closes it.
pub fn agent_end(app: &AppHandle, reply: u64, answer: Option<(String, String)>) {
    if reply == 0 {
        // No card waits for it (a voice question, a routine): the answer opens in the chat (#252).
        if let Some(exchange) = answer {
            let s = settings(app);
            if let Ok(id) = app
                .state::<crate::chat::ChatState>()
                .create_thread_with(&s, &[exchange])
            {
                let app = app.clone();
                crate::lock::off_callback(move || crate::chat::open_thread(&app, id));
            }
        }
        return;
    }
    {
        let mut g = session();
        let Some(x) = g.as_mut().filter(|x| x.run == reply) else {
            return; // closed, or a newer bubble
        };
        let Some((question, text)) = answer else {
            drop(g);
            return close(app);
        };
        x.history.push((question, text.clone()));
        drop(g);
        if let Some(w) = app.get_webview_window(LABEL) {
            let _ = w.show();
            let _ = w.set_focus();
        }
        let _ = app.emit_to(
            LABEL,
            "ai://delta",
            Delta {
                id: reply,
                text: &text,
            },
        );
        let _ = app.emit_to(
            LABEL,
            "ai://done",
            Done {
                id: reply,
                text: text.clone(),
                diff: None,
                note: None,
            },
        );
        pebble::cue(app, teko_pebble::activity::Cue::Answer);
        crate::sfx::play(app, teko_core::sfx::Sfx::Answer);
        crate::read_aloud::answer(app, &text);
    }
}

/// "Continue in chat": the last exchange becomes a thread and the chat window opens on it.
#[tauri::command]
pub fn continue_in_chat(app: AppHandle) -> Result<(), String> {
    let exchanges = session()
        .as_ref()
        .map(|x| x.history.clone())
        .filter(|h| !h.is_empty())
        .ok_or("generic")?;
    let s = settings(&app);
    let id = app
        .state::<crate::chat::ChatState>()
        .create_thread_with(&s, &exchanges)?;
    close(&app);
    crate::lock::off_callback(move || crate::chat::open_thread(&app, id));
    Ok(())
}

/// Streams `action` on the selection as `ai://delta|done|error` events tagged with `id`.
/// Errors returned here are codes the UI turns into words: no_key, empty, generic.
#[tauri::command]
pub fn run_action(app: AppHandle, id: u64, action: Action) -> Result<(), String> {
    let s = settings(&app);
    // Ask with nothing selected: Teko is the person's hands on the PC (Free). It does the order
    // on its own in any window, or answers it here when it is a question.
    if let Action::Ask { question } = &action {
        let job = session()
            .as_mut()
            .filter(|x| {
                x.open.mode == "ask"
                    && x.open.source == "selection"
                    && x.history.is_empty()
                    && x.hwnd != 0
                    && !question.trim().is_empty()
            })
            .map(|x| {
                x.run = id;
                x.hwnd
            });
        if let Some(hwnd) = job {
            // Hidden, not closed: an answer comes back to this card.
            if let Some(w) = app.get_webview_window(LABEL) {
                let _ = w.hide();
            }
            crate::guide::begin_free(&app, hwnd, question.trim().to_string(), id);
            return Ok(());
        }
    }
    let (selection, lang) = match session().as_ref() {
        Some(x) => (x.open.selection.clone(), x.open.lang.clone()),
        None => return Err("generic".into()),
    };
    let list = actions::resolve(&s.actions);
    // A custom action that runs without the AI (#258, #259): do it, then the bubble goes.
    if let Action::Run { id: wanted, .. } = &action {
        if let Some(def) = list
            .iter()
            .find(|a| a.id == *wanted && a.does != actions::Does::Ai)
        {
            let hwnd = session().as_ref().map_or(0, |x| x.hwnd);
            run_plain(def, &selection, hwnd)?;
            close(&app);
            return Ok(());
        }
    }
    let prompt =
        actions::prompt_for(&action, &list, &selection, &lang, &prompt_opts(&s)).map_err(|e| {
            match e {
                actions::PromptError::Empty => "empty",
                actions::PromptError::Unknown => "generic",
            }
        })?;
    let def = match &action {
        Action::Run { id, .. } => list.iter().find(|a| a.id == *id),
        Action::Ask { .. } | Action::FollowUp { .. } | Action::AskPicture { .. } => None,
    };
    let cfg = ai_config(&settings_for(&s, def))?;
    let ran = Ran {
        kind: actions::kind_of(&action, &list),
        turn: actions::turn_text(&action, &list, &selection),
        selection: selection.clone(),
        lang: lang.clone(),
    };
    let earlier = match &action {
        Action::FollowUp { .. } => session()
            .as_ref()
            .map(|x| x.history.clone())
            .unwrap_or_default(),
        _ => Vec::new(),
    };
    let follow_up = !earlier.is_empty();
    let mut system = prompt.system.clone();
    let used = crate::memory::apply(&s, &prompt.user, &mut system);
    if !used.is_empty() {
        let _ = app.emit_to(LABEL, "ai://memories", Memories { id, items: &used });
    }
    let mut req = follow_up_request(&earlier, &system, &prompt.user);
    if matches!(action, Action::AskPicture { .. }) {
        let png = session()
            .as_ref()
            .and_then(|x| x.picture.clone())
            .ok_or("generic")?;
        if let Some(last) = req.messages.last_mut() {
            last.content.push(Part::Image {
                mime: "image/png".into(),
                data_b64: crate::chat::base64(&png),
            });
        }
    }
    let token = CancellationToken::new();
    {
        let mut g = session();
        let x = g.as_mut().ok_or("generic")?;
        if let Some(old) = x.cancel.replace(token.clone()) {
            old.cancel();
        }
        x.run = id;
        x.answer = None;
        if !follow_up {
            x.history.clear();
        }
    }
    crate::read_aloud::stop_speech(app.clone());
    pebble::cue(&app, teko_pebble::activity::Cue::Ask);
    tauri::async_runtime::spawn(async move {
        let mut reader = crate::read_aloud::Feeder::new(&app);
        let res = stream_resilient(&cfg, &req, &token, |d| {
            reader.push(d);
            let _ = app.emit_to(LABEL, "ai://delta", Delta { id, text: d });
        })
        .await;
        finish(&app, id, &ran, res, cfg.provider);
    });
    Ok(())
}

/// Runs a custom action that needs no AI. Err is an `err.*` code for the bubble.
fn run_plain(def: &Resolved, selection: &str, hwnd: isize) -> Result<(), String> {
    let failed = |e: String, code: &str| {
        crate::log(&format!("custom action {}: {e}", def.id));
        code.to_string()
    };
    match def.does {
        actions::Does::Ai => Err("generic".into()),
        actions::Does::Website => {
            let url = actions::website_url(&def.target, selection).ok_or("act_site")?;
            teko_win::control::open_web(&url).map_err(|e| failed(e, "act_site"))
        }
        actions::Does::Program => {
            if def.target.trim().is_empty() {
                return Err("act_program".into());
            }
            let args = actions::program_args(&def.args, selection);
            teko_win::control::run_program(&def.target, &args).map_err(|e| failed(e, "act_program"))
        }
        actions::Does::Keys => {
            let combo = teko_core::command::normalize_combo(&def.target).ok_or("act_keys")?;
            // Windows drops keys sent to an app running as administrator: say so instead.
            if hwnd == 0 || teko_win::foreground::input_blocked(hwnd) {
                return Err("act_admin".into());
            }
            teko_win::control::press_keys(hwnd, &combo).map_err(|e| failed(e, "act_keys"))
        }
    }
}

/// How many earlier exchanges a follow-up carries.
const FOLLOW_UP_PAIRS: usize = 4;

/// The request for `user`: with earlier exchanges as real turns (newest few), else a single message.
pub(crate) fn follow_up_request(
    earlier: &[(String, String)],
    system: &str,
    user: &str,
) -> ChatRequest {
    let skip = earlier.len().saturating_sub(FOLLOW_UP_PAIRS);
    let msg = |role, text: &str| Message {
        role,
        content: vec![Part::Text(text.to_string())],
    };
    let mut messages: Vec<Message> = earlier[skip..]
        .iter()
        .flat_map(|(q, a)| [msg(Role::User, q), msg(Role::Assistant, a)])
        .collect();
    messages.push(msg(Role::User, user));
    ChatRequest {
        system: Some(system.to_string()),
        messages,
    }
}

/// What a finished run needs to know about the request that started it.
struct Ran {
    kind: Kind,
    /// The request as a chat message, for Continue in chat.
    turn: String,
    selection: String,
    lang: String,
}

fn finish(
    app: &AppHandle,
    id: u64,
    ran: &Ran,
    res: Result<teko_ai::Answer, AiError>,
    chosen: Provider,
) {
    // Who answered, when the model asked for was busy or out of quota.
    let note = res.as_ref().ok().and_then(|a| a.fallback_note(chosen));
    let res = res.map(|a| a.text);
    let Ran {
        kind,
        turn,
        selection,
        lang,
    } = ran;
    {
        let mut g = session();
        match g.as_mut() {
            Some(x) if x.run == id => {
                x.cancel = None;
                if let Ok(text) = &res {
                    x.answer = kind.replaces().then(|| tidy(selection, text));
                    x.history.push((turn.clone(), text.trim().to_string()));
                }
            }
            _ => return, // closed or superseded
        }
    }
    match res {
        Ok(text) => {
            let text = text.trim().to_string();
            let diff = kind.is_edit().then(|| word_diff(selection.trim(), &text));
            let _ = app.emit_to(
                LABEL,
                "ai://done",
                Done {
                    id,
                    text: text.clone(),
                    diff,
                    note,
                },
            );
            pebble::cue(app, teko_pebble::activity::Cue::Answer);
            crate::sfx::play(app, teko_core::sfx::Sfx::Answer);
            crate::read_aloud::answer(app, &text);
        }
        Err(AiError::Cancelled) => {}
        Err(e) => {
            log(&format!("ai error: {e:?}"));
            let message = e.user_message(lang);
            let _ = app.emit_to(LABEL, "ai://error", Failed { id, message });
            pebble::cue(app, teko_pebble::activity::Cue::Fail);
            crate::sfx::play(app, teko_core::sfx::Sfx::Oops);
        }
    }
}

/// Tab: hide the bubble, paste the answer into the window the selection came from.
/// On failure the answer is on the clipboard, the bubble comes back and the UI gets "copied".
#[tauri::command]
pub async fn bubble_replace(
    app: AppHandle,
    text: Option<String>,
    html: Option<String>,
) -> Result<(), String> {
    let (hwnd, text) = {
        let mut g = session();
        let x = g.as_mut().ok_or("generic")?;
        let answer = x.answer.clone().ok_or("generic")?;
        // A formatted result comes from the window; it keeps the selection's edge whitespace too.
        let text = text.map_or(answer.clone(), |t| same_edges(&answer, t.trim()));
        x.replacing = true;
        (x.hwnd, text)
    };
    let win = app.get_webview_window(LABEL);
    if let Some(w) = &win {
        let _ = w.hide();
    }
    let res = tauri::async_runtime::spawn_blocking(move || {
        teko_win::paste_rich(hwnd, &text, html.as_deref()).map_err(|e| (e, text))
    })
    .await;
    let code = match res {
        Ok(Ok(())) => {
            crate::sfx::play(&app, teko_core::sfx::Sfx::Replace);
            close_with(&app, false);
            return Ok(());
        }
        // Foreground/Elevated/Input leave the text on the clipboard; a clipboard error may not.
        Ok(Err((PasteError::Clipboard(e), text))) => {
            log(&format!("paste failed: clipboard {e:?}"));
            match teko_win::clipboard::set_text(&text) {
                Ok(()) => "copied",
                Err(e) => {
                    log(&format!("copy after failed paste failed: {e:?}"));
                    "generic"
                }
            }
        }
        Ok(Err((e, _))) => {
            log(&format!("paste failed: {e:?}"));
            "copied"
        }
        Err(e) => {
            log(&format!("paste task failed: {e}"));
            "generic"
        }
    };
    if let Some(x) = session().as_mut() {
        x.replacing = false;
    }
    if let Some(w) = &win {
        let _ = w.show();
        let _ = w.set_focus();
    }
    set_mood(&app, Mood::Oops);
    Err(code.into())
}

/// `body` with the whitespace `like` starts and ends with.
fn same_edges(like: &str, body: &str) -> String {
    let lead = &like[..like.len() - like.trim_start().len()];
    let rest = &like[lead.len()..];
    let trail = &rest[rest.trim_end().len()..];
    format!("{lead}{body}{trail}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_formatted_replace_keeps_the_selection_edges() {
        assert_eq!(same_edges("  old text\n", "new"), "  new\n");
        assert_eq!(same_edges("x", "y"), "y");
        assert_eq!(same_edges("   ", "y"), "   y");
    }

    #[test]
    fn a_follow_up_carries_the_newest_exchanges_as_turns() {
        let pair = |n: usize| (format!("q{n}"), format!("a{n}"));
        let none = follow_up_request(&[], "sys", "now");
        assert_eq!(none.messages.len(), 1);
        let earlier: Vec<_> = (1..=6).map(pair).collect();
        let r = follow_up_request(&earlier, "sys", "now");
        let texts: Vec<String> = r
            .messages
            .iter()
            .map(|m| match &m.content[0] {
                Part::Text(t) => t.clone(),
                _ => String::new(),
            })
            .collect();
        assert_eq!(
            texts,
            ["q3", "a3", "q4", "a4", "q5", "a5", "q6", "a6", "now"]
        );
        assert_eq!(r.system.as_deref(), Some("sys"));
        assert!(r.messages.iter().step_by(2).all(|m| m.role == Role::User));
    }

    #[test]
    fn developer_key_variables_exist_only_for_providers_with_keys() {
        assert_eq!(env_key_name("gemini"), Some("GEMINI_API_KEY"));
        assert_eq!(env_key_name("anthropic"), Some("ANTHROPIC_API_KEY"));
        assert_eq!(env_key_name("openai"), Some("OPENAI_API_KEY"));
        assert_eq!(env_key_name("ollama"), None);
        assert_eq!(env_key_name("evil"), None);
    }

    #[test]
    fn every_settings_provider_maps() {
        for p in crate::commands::PROVIDERS {
            assert!(provider(p).is_some(), "{p}");
        }
        assert_eq!(provider("Gemini"), None);
    }

    #[test]
    fn request_has_system_and_one_user_text() {
        let r = ai_request("sys".into(), "u".into());
        assert_eq!(r.system.as_deref(), Some("sys"));
        assert_eq!(r.messages.len(), 1);
        assert_eq!(r.messages[0].content, vec![Part::Text("u".into())]);
    }

    #[test]
    fn done_event_json_shape() {
        let d = Done {
            id: 7,
            text: "b".into(),
            diff: Some(word_diff("a", "b")),
            note: None,
        };
        assert_eq!(
            serde_json::to_string(&d).unwrap(),
            r#"{"id":7,"text":"b","diff":[{"kind":"del","text":"a"},{"kind":"ins","text":"b"}],"note":null}"#
        );
    }

    #[test]
    fn ollama_never_needs_a_key() {
        assert!(!needs_key("ollama"));
    }
}
