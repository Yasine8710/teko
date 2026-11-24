//! The bubble window beside Pebble: created once, then shown, hidden and reused.

use crate::{log, pebble, State};
use serde::Serialize;
use std::sync::Mutex;
use tauri::{
    AppHandle, Emitter, Manager, PhysicalPosition, PhysicalSize, WebviewUrl, WebviewWindow,
    WebviewWindowBuilder, WindowEvent,
};
use teko_ai::{
    retry_on_quota, stream, AiError, CancellationToken, ChatRequest, Message, Part, Provider,
    ProviderConfig, Role, QUOTA_RETRY_DELAY,
};
use teko_core::actions::{build_prompt, tidy, Action};
use teko_core::diff::{word_diff, Seg};
use teko_core::dock::{bubble_origin, Rect};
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
    /// The last finished exchange (what the user asked, what Teko answered), for Continue in chat.
    pub last: Option<(String, String)>,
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
    let w = WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App("bubble.html".into()))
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
        last: None,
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
    let Some(old) = session().take() else {
        return;
    };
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

#[tauri::command]
pub fn bubble_close(app: AppHandle) {
    close(&app);
}

#[tauri::command]
pub fn copy_text(text: String) -> Result<(), String> {
    teko_win::clipboard::set_text(&text).map_err(|e| {
        log(&format!("copy failed: {e:?}"));
        "Windows could not copy the text.".to_string()
    })
}

/// shortcut: the settings window does not exist yet (later issue); this only logs.
#[tauri::command]
pub fn open_settings(app: AppHandle) {
    close(&app);
    crate::settings_win::open(&app);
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
        _ => return None,
    })
}

/// The stored key. Err means Credential Manager failed (logged).
fn key_for(name: &str) -> Result<Option<String>, ()> {
    keys::get(keys::SERVICE, name).map_err(|e| log(&format!("credential read failed: {e:?}")))
}

/// Ollama runs locally and needs no key.
pub(crate) fn needs_key(name: &str) -> bool {
    name != "ollama" && !matches!(key_for(name), Ok(Some(_)))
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
        lang: s.ui_lang,
        mode: if text { "text" } else { "ask" },
        selection,
        notice,
        voice: None,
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

pub fn is_open() -> bool {
    session().is_some()
}

fn set_mood(app: &AppHandle, m: Mood) {
    let _ = app.run_on_main_thread(move || pebble::mood(m));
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

/// The provider, saved key and chosen model from the settings. Err is a UI code: no_key or generic.
pub(crate) fn ai_config(s: &teko_core::settings::Settings) -> Result<ProviderConfig, &'static str> {
    let Some(prov) = provider(&s.provider) else {
        log(&format!("unknown provider in settings: {}", s.provider));
        return Err("generic");
    };
    let key = key_for(&s.provider).map_err(|_| "generic")?;
    if key.is_none() && prov != Provider::Ollama {
        return Err("no_key");
    }
    let mut cfg = ProviderConfig::new(prov, key);
    if !s.model.trim().is_empty() {
        cfg.model = s.model.trim().to_string();
    }
    Ok(cfg)
}

/// What the user asked, as a chat message: the action in words with the selection under it.
pub(crate) fn turn_text(action: &Action, selection: &str) -> String {
    let sel = selection.trim();
    let with = |head: String| {
        if sel.is_empty() {
            head
        } else {
            format!("{head}\n\n{sel}")
        }
    };
    match action {
        Action::Ask { question } => with(question.trim().to_string()),
        Action::Fix => with("Fix this text:".into()),
        Action::Rewrite => with("Rewrite this text:".into()),
        Action::Explain => with("Explain this:".into()),
        Action::Translate {
            target_lang: Some(l),
        } => with(format!("Translate this into {l}:")),
        Action::Translate { target_lang: None } => with("Translate this:".into()),
    }
}

/// "Continue in chat": the last exchange becomes a thread and the chat window opens on it.
#[tauri::command]
pub fn continue_in_chat(app: AppHandle) -> Result<(), String> {
    let (user, answer) = session()
        .as_ref()
        .and_then(|x| x.last.clone())
        .ok_or("generic")?;
    let s = settings(&app);
    let id = app
        .state::<crate::chat::ChatState>()
        .create_thread_with(&s, &user, &answer)?;
    close(&app);
    crate::chat::open_thread(&app, id);
    Ok(())
}

/// Streams `action` on the selection as `ai://delta|done|error` events tagged with `id`.
/// Errors returned here are codes the UI turns into words: no_key, empty, generic.
#[tauri::command]
pub fn run_action(app: AppHandle, id: u64, action: Action) -> Result<(), String> {
    let s = settings(&app);
    let (selection, lang) = match session().as_ref() {
        Some(x) => (x.open.selection.clone(), x.open.lang.clone()),
        None => return Err("generic".into()),
    };
    let prompt = build_prompt(&action, &selection, &lang).ok_or("empty")?;
    let cfg = ai_config(&s)?;
    let req = ai_request(prompt.system, prompt.user);
    let token = CancellationToken::new();
    {
        let mut g = session();
        let x = g.as_mut().ok_or("generic")?;
        if let Some(old) = x.cancel.replace(token.clone()) {
            old.cancel();
        }
        x.run = id;
        x.answer = None;
        x.last = None;
    }
    set_mood(&app, Mood::Thinking);
    tauri::async_runtime::spawn(async move {
        let res = retry_on_quota(QUOTA_RETRY_DELAY, || {
            stream(&cfg, &req, &token, |d| {
                let _ = app.emit_to(LABEL, "ai://delta", Delta { id, text: d });
            })
        })
        .await;
        finish(&app, id, &action, &selection, &lang, res);
    });
    Ok(())
}

fn finish(
    app: &AppHandle,
    id: u64,
    action: &Action,
    selection: &str,
    lang: &str,
    res: Result<String, AiError>,
) {
    {
        let mut g = session();
        match g.as_mut() {
            Some(x) if x.run == id => {
                x.cancel = None;
                if let Ok(text) = &res {
                    x.answer = action.replaces().then(|| tidy(selection, text));
                    x.last = Some((turn_text(action, selection), text.trim().to_string()));
                }
            }
            _ => return, // closed or superseded
        }
    }
    match res {
        Ok(text) => {
            let text = text.trim().to_string();
            let diff = action.is_edit().then(|| word_diff(selection.trim(), &text));
            let _ = app.emit_to(LABEL, "ai://done", Done { id, text, diff });
            set_mood(app, Mood::Happy);
        }
        Err(AiError::Cancelled) => {}
        Err(e) => {
            log(&format!("ai error: {e:?}"));
            let message = e.user_message(lang);
            let _ = app.emit_to(LABEL, "ai://error", Failed { id, message });
            set_mood(app, Mood::Oops);
        }
    }
}

/// Tab: hide the bubble, paste the answer into the window the selection came from.
/// On failure the answer is on the clipboard, the bubble comes back and the UI gets "copied".
#[tauri::command]
pub async fn bubble_replace(app: AppHandle) -> Result<(), String> {
    let (hwnd, text) = {
        let mut g = session();
        let x = g.as_mut().ok_or("generic")?;
        let text = x.answer.clone().ok_or("generic")?;
        x.replacing = true;
        (x.hwnd, text)
    };
    let win = app.get_webview_window(LABEL);
    if let Some(w) = &win {
        let _ = w.hide();
    }
    let res = tauri::async_runtime::spawn_blocking(move || {
        teko_win::paste_text(hwnd, &text).map_err(|e| (e, text))
    })
    .await;
    let code = match res {
        Ok(Ok(())) => {
            close(&app);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn turn_text_names_the_action_and_keeps_the_selection() {
        assert_eq!(
            turn_text(&Action::Fix, " teh cat "),
            "Fix this text:\n\nteh cat"
        );
        let ask = Action::Ask {
            question: " why? ".into(),
        };
        assert_eq!(turn_text(&ask, ""), "why?");
        assert_eq!(turn_text(&ask, "some text"), "why?\n\nsome text");
        let tr = Action::Translate {
            target_lang: Some("French".into()),
        };
        assert_eq!(turn_text(&tr, "hi"), "Translate this into French:\n\nhi");
        assert_eq!(turn_text(&Action::Explain, ""), "Explain this:");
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
        };
        assert_eq!(
            serde_json::to_string(&d).unwrap(),
            r#"{"id":7,"text":"b","diff":[{"kind":"del","text":"a"},{"kind":"ins","text":"b"}]}"#
        );
    }

    #[test]
    fn ollama_never_needs_a_key() {
        assert!(!needs_key("ollama"));
    }
}
