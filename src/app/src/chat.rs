//! Chat: threads and messages in the local SQLite history, streamed answers and attachments.
//! Image, PDF and voice bytes are sent to the provider once and never stored; only a descriptor
//! is kept (a voice note keeps its transcript). Office files arrive as their extracted text.

use crate::{log, State};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager, WebviewUrl, WebviewWindowBuilder};
use teko_ai::{stream_resilient, AiError, CancellationToken, ChatRequest, Message, Part, Role};
use teko_core::history::{self, Store};
use teko_core::office::{self, OfficeError};
use teko_core::settings::Settings;
use teko_win::audio::{AudioError, Recorder};

const LABEL: &str = "chat";
const SYSTEM: &str = "You are Teko, a friendly assistant on the user's Windows PC. Answer clearly \
and briefly. Reply in the language the user writes in.";

const MAX_CONTEXT_MSGS: usize = 40;
const MAX_CONTEXT_CHARS: usize = 60_000;
const MAX_ATTACHMENTS: usize = 6;
/// Base64 length of a 5 MB image.
const MAX_IMAGE_B64: usize = 7_000_000;
const MAX_TEXT_BYTES: usize = 200_000;
/// Base64 length of a 10 MB PDF.
const MAX_PDF_B64: usize = 14_000_000;
/// Base64 length of a 15 MB Word, PowerPoint or Excel file.
const MAX_OFFICE_B64: usize = 21_000_000;
const MAX_VOICE_CHARS: usize = 20_000;
const MAX_WAVE_BARS: usize = 64;
const MAX_VOICE_MS: u32 = 15 * 60 * 1000;
const MAX_NAME_CHARS: usize = 120;
const IMAGE_TYPES: [&str; 4] = ["image/png", "image/jpeg", "image/webp", "image/gif"];
/// Screenshots are shrunk to this longest edge, then further until the PNG is small enough.
const SHOT_EDGE: u32 = 1920;
const SHOT_MAX_BYTES: usize = 4_000_000;

#[derive(Default)]
pub struct ChatState {
    store: Mutex<Option<Store>>,
    runs: Mutex<HashMap<u64, CancellationToken>>,
    /// A thread "Continue in chat" made before the window existed; the window takes it on load.
    pending: Mutex<Option<i64>>,
    /// The voice note being recorded and when it started.
    rec: Mutex<Option<(Recorder, Instant)>>,
    /// A Kumo drop's question for the small chat; the window takes it (`chat_take_ask`).
    ask: Mutex<Option<Ask>>,
}

/// What a Kumo drop on an Ask AI action asks: the window sends it as the first message of a new
/// chat, opened small beside Kumo.
#[derive(Clone, Serialize)]
pub struct Ask {
    /// The new chat's name: the dropped file or folder (the person can rename it).
    title: String,
    text: String,
    attachments: Vec<AttachmentIn>,
}

impl ChatState {
    fn with_store<T>(&self, f: impl FnOnce(&Store) -> history::Result<T>) -> Result<T, String> {
        let mut g = self.store.lock().unwrap_or_else(|e| e.into_inner());
        if g.is_none() {
            *g = Some(Store::open(&history::default_path()).map_err(|e| {
                log(&format!("history open failed: {e}"));
                "Teko could not open your history.".to_string()
            })?);
        }
        f(g.as_ref().expect("opened above")).map_err(|e| {
            log(&format!("history error: {e}"));
            "Teko could not read or save your history.".to_string()
        })
    }

    /// A thread holding the exchanges (question, answer) from the bubble, for "Continue in chat".
    pub(crate) fn create_thread_with(
        &self,
        s: &Settings,
        exchanges: &[(String, String)],
    ) -> Result<i64, String> {
        let first = exchanges.first().map_or("", |(q, _)| q.as_str());
        let model = stored_model(&s.provider, &s.model);
        self.with_store(|st| {
            let t = st.new_thread(&title_from(first), &model)?;
            for (user, answer) in exchanges {
                st.add_message(t.id, "user", user, &Value::Null)?;
                st.add_message(t.id, "assistant", answer, &Value::Null)?;
            }
            Ok(t.id)
        })
    }

    /// A chat named `title` with one exchange (meeting notes: the transcript, then the notes).
    pub(crate) fn create_titled(
        &self,
        s: &Settings,
        title: &str,
        user: &str,
        answer: &str,
    ) -> Result<i64, String> {
        let model = stored_model(&s.provider, &s.model);
        self.with_store(|st| {
            let t = st.new_thread(title, &model)?;
            st.add_message(t.id, "user", user, &Value::Null)?;
            st.add_message(t.id, "assistant", answer, &Value::Null)?;
            Ok(t.id)
        })
    }
}

// ---------- pure helpers ----------

/// The thread title: the first line of the first message, cut to 48 characters.
pub(crate) fn title_from(text: &str) -> String {
    let line = text
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .unwrap_or("");
    if line.is_empty() {
        return "New chat".into();
    }
    let mut t: String = line.chars().take(48).collect();
    if line.chars().count() > 48 {
        t.push('…');
    }
    t
}

/// Threads remember their model as "provider|model", so a model of a provider you left is
/// never sent to the new one. Empty model: the provider's default.
pub(crate) fn stored_model(provider: &str, model: &str) -> String {
    if model.trim().is_empty() {
        String::new()
    } else {
        format!("{provider}|{}", model.trim())
    }
}

/// The model to use for `provider` from a stored "provider|model"; None for another provider.
pub(crate) fn model_for(stored: &str, provider: &str) -> Option<String> {
    let (p, m) = stored.split_once('|')?;
    (p == provider && !m.is_empty()).then(|| m.to_string())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Turn {
    pub role: Role,
    pub text: String,
}

/// Keeps the newest turns that fit the budget (the last one always stays) and starts at a user
/// turn, which every provider requires.
pub(crate) fn trim_context(turns: Vec<Turn>, max_msgs: usize, max_chars: usize) -> Vec<Turn> {
    let mut kept: Vec<Turn> = Vec::new();
    let mut chars = 0usize;
    for t in turns.into_iter().rev() {
        let n = t.text.chars().count();
        if !kept.is_empty() && (kept.len() >= max_msgs || chars + n > max_chars) {
            break;
        }
        chars += n;
        kept.push(t);
    }
    kept.reverse();
    while kept.first().is_some_and(|t| t.role == Role::Assistant) {
        kept.remove(0);
    }
    kept
}

/// What a stored message says to the AI: its text, the text files it carried, and a note for
/// images (whose bytes are gone).
fn message_text(content: &str, attachments: &Value) -> String {
    let mut out = content.to_string();
    for a in attachments.as_array().into_iter().flatten() {
        let name = a["name"].as_str().unwrap_or("file");
        match (a["kind"].as_str(), a["text"].as_str()) {
            (Some("text"), Some(t)) => out.push_str(&format!("\n\n[File: {name}]\n{t}")),
            (Some("image"), _) => out.push_str(&format!("\n\n[An image was attached: {name}]")),
            (Some("pdf"), _) => out.push_str(&format!("\n\n[A PDF was attached: {name}]")),
            (Some("voice"), Some(t)) => out.push_str(&format!("\n\n[Voice note]\n{t}")),
            _ => {}
        }
    }
    out.trim_start().to_string()
}

const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

pub(crate) fn base64(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for c in bytes.chunks(3) {
        let n = (c[0] as u32) << 16
            | (*c.get(1).unwrap_or(&0) as u32) << 8
            | *c.get(2).unwrap_or(&0) as u32;
        out.push(B64[(n >> 18) as usize & 63] as char);
        out.push(B64[(n >> 12) as usize & 63] as char);
        out.push(if c.len() > 1 {
            B64[(n >> 6) as usize & 63] as char
        } else {
            '='
        });
        out.push(if c.len() > 2 {
            B64[n as usize & 63] as char
        } else {
            '='
        });
    }
    out
}

fn is_base64(s: &str) -> bool {
    s.bytes()
        .all(|b| b.is_ascii_alphanumeric() || b == b'+' || b == b'/' || b == b'=')
}

// ---------- attachments ----------

#[derive(Deserialize, Serialize, Clone, Debug)]
pub struct AttachmentIn {
    /// "image" or "pdf" (base64 `data` + `mime`), "text" (the file's text in `data`) or "voice"
    /// (the transcript in `data`, plus its length and level bars for the bubble).
    pub kind: String,
    pub name: String,
    #[serde(default)]
    pub mime: Option<String>,
    pub data: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dur_ms: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wave: Option<Vec<u8>>,
}

/// Refuses anything the UI should not have sent. Err is a UI code: too_big or generic.
fn validate_attachments(list: &[AttachmentIn]) -> Result<(), &'static str> {
    if list.len() > MAX_ATTACHMENTS {
        return Err("too_big");
    }
    for a in list {
        if a.name.chars().count() > MAX_NAME_CHARS || a.name.chars().any(char::is_control) {
            return Err("generic");
        }
        match a.kind.as_str() {
            "image" => {
                if !a.mime.as_deref().is_some_and(|m| IMAGE_TYPES.contains(&m))
                    || !is_base64(&a.data)
                {
                    return Err("generic");
                }
                if a.data.len() > MAX_IMAGE_B64 {
                    return Err("too_big");
                }
            }
            "text" => {
                if a.data.len() > MAX_TEXT_BYTES {
                    return Err("too_big");
                }
            }
            "pdf" => {
                if a.mime.as_deref() != Some("application/pdf") || !is_base64(&a.data) {
                    return Err("generic");
                }
                if a.data.len() > MAX_PDF_B64 {
                    return Err("too_big");
                }
            }
            "voice" => {
                if a.data.trim().is_empty()
                    || a.data.chars().count() > MAX_VOICE_CHARS
                    || a.wave.as_ref().is_some_and(|w| w.len() > MAX_WAVE_BARS)
                    || a.dur_ms.is_some_and(|d| d > MAX_VOICE_MS)
                {
                    return Err("generic");
                }
            }
            _ => return Err("generic"),
        }
    }
    Ok(())
}

/// What is stored: image and PDF bytes never, text files and voice transcripts in full (later
/// turns still need them).
fn descriptors(list: &[AttachmentIn]) -> Value {
    Value::Array(
        list.iter()
            .map(|a| match a.kind.as_str() {
                "text" => json!({"kind": "text", "name": a.name, "text": a.data}),
                "pdf" => json!({"kind": "pdf", "name": a.name}),
                "voice" => json!({
                    "kind": "voice", "name": a.name, "text": a.data,
                    "dur_ms": a.dur_ms.unwrap_or(0), "wave": a.wave.clone().unwrap_or_default()
                }),
                _ => json!({"kind": "image", "name": a.name}),
            })
            .collect(),
    )
}

/// What names a new thread: the typed text, else a voice note's words, else the first file name.
/// A dropped chat's name: the first item's name, "+N" for the others.
fn drop_title(paths: &[PathBuf]) -> String {
    let Some(first) = paths.first() else {
        return String::new();
    };
    let name = first
        .file_name()
        .map_or_else(|| first.to_string_lossy(), |n| n.to_string_lossy());
    match paths.len() {
        1 => title_from(&name),
        n => format!("{} +{}", title_from(&name), n - 1),
    }
}

fn title_source<'a>(text: &'a str, list: &'a [AttachmentIn]) -> &'a str {
    if !text.trim().is_empty() {
        return text;
    }
    list.iter()
        .find(|a| a.kind == "voice")
        .or(list.first())
        .map_or("", |a| if a.kind == "voice" { &a.data } else { &a.name })
}

// ---------- DTOs ----------

#[derive(Serialize)]
pub struct ThreadDto {
    id: i64,
    title: String,
    created: i64,
    updated: i64,
    /// The model chosen for this thread under the current provider; empty is the default.
    model: String,
    /// What started it ("kind/name" of the first attachment), for its icon in the rail.
    lead: String,
}

#[derive(Serialize)]
pub struct MessageDto {
    id: i64,
    role: String,
    content: String,
    attachments: Value,
    created: i64,
}

#[derive(Serialize)]
pub struct OpenDto {
    thread: ThreadDto,
    messages: Vec<MessageDto>,
}

#[derive(Serialize)]
pub struct HitDto {
    thread_id: i64,
    message_id: i64,
    thread_title: String,
    /// Matched words sit between \u{2} and \u{3}; the UI splits there and uses textContent.
    snippet: String,
    created: i64,
}

fn thread_dto(t: history::Thread, provider: &str) -> ThreadDto {
    ThreadDto {
        model: model_for(&t.model, provider).unwrap_or_default(),
        id: t.id,
        title: t.title,
        created: t.created,
        updated: t.updated,
        lead: t.lead,
    }
}

fn current_provider(state: &State) -> String {
    state
        .0
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .provider
        .clone()
}

// ---------- window ----------

/// The chat card's window, and the small one a Kumo drop opens beside Kumo (logical pixels; the
/// frame leaves room for the card's shadow).
const FULL: (f64, f64) = (1000.0, 700.0);
const SMALL: (f64, f64) = (400.0, 540.0);
/// How long the small chat takes to grow into the full one (chat.html uses the same time).
const GROW_MS: f64 = 320.0;

pub fn open_window(app: &AppHandle) {
    if let Some(w) = app.get_webview_window(LABEL) {
        let _ = w.unminimize();
        // a small chat from a Kumo drop opens full size from the shortcut or the tray
        let _ = w.set_size(tauri::LogicalSize::new(FULL.0, FULL.1));
        let _ = w.center();
        let _ = w.show();
        let _ = w.set_focus();
        let _ = app.emit_to(LABEL, "chat://show", ());
        return;
    }
    build(app, true);
}

fn build(app: &AppHandle, visible: bool) -> Option<tauri::WebviewWindow> {
    // Same app data dir as every other window: one WebView2 environment (Orbit lesson 6).
    // The native drop handler is off so the page gets ordinary drops (files, images).
    let built = crate::lock::locked(WebviewWindowBuilder::new(
        app,
        LABEL,
        WebviewUrl::App("chat.html".into()),
    ))
    .title("Teko chat")
    // Borderless and transparent: the page draws the card, its shadow and its own close button.
    .decorations(false)
    .transparent(true)
    .shadow(false)
    // A fixed card in the middle of the screen (centred again on every open).
    .inner_size(FULL.0, FULL.1)
    .resizable(false)
    .disable_drag_drop_handler()
    .center()
    .visible(visible)
    .build();
    built
        .map_err(|e| log(&format!("chat window failed: {e}")))
        .ok()
}

/// Opens the chat small beside Kumo and has it send `text` with the dropped files as a new chat.
/// Call off the main thread (it may build the window).
pub(crate) fn ask_small(
    app: &AppHandle,
    paths: &[PathBuf],
    text: String,
    attachments: Vec<AttachmentIn>,
) {
    let title = drop_title(paths);
    *app.state::<ChatState>()
        .ask
        .lock()
        .unwrap_or_else(|e| e.into_inner()) = Some(Ask {
        title,
        text,
        attachments,
    });
    let Some(w) = app.get_webview_window(LABEL).or_else(|| build(app, false)) else {
        return;
    };
    // ask_small runs on a worker thread, where Kumo's window cannot be reached directly
    place_small(&w, crate::pebble::rect_off_main(app));
    let _ = w.unminimize();
    let _ = w.show();
    let _ = w.set_focus();
    let _ = app.emit_to(LABEL, "chat://ask", ());
}

/// Physical bounds for the small chat: on Kumo's inner side, above or below it, inside the
/// usable screen; the middle of the main screen when Kumo is hidden.
fn small_bounds(kumo: Option<teko_core::dock::Rect>, scale: f64) -> (i32, i32, i32, i32) {
    let (w, h) = ((SMALL.0 * scale) as i32, (SMALL.1 * scale) as i32);
    let Some(k) = kumo else {
        let a = teko_pebble::window::primary_work_area();
        return ((a.left + a.right - w) / 2, (a.top + a.bottom - h) / 2, w, h);
    };
    let (cx, cy) = ((k.left + k.right) / 2, (k.top + k.bottom) / 2);
    let a = teko_pebble::window::work_area_at(cx, cy);
    let x = if cx > (a.left + a.right) / 2 {
        k.right - w
    } else {
        k.left
    };
    let y = if cy > (a.top + a.bottom) / 2 {
        k.top - h
    } else {
        k.bottom
    };
    (
        x.clamp(a.left, (a.right - w).max(a.left)),
        y.clamp(a.top, (a.bottom - h).max(a.top)),
        w,
        h,
    )
}

fn place_small(w: &tauri::WebviewWindow, kumo: Option<teko_core::dock::Rect>) {
    let (x, y, cw, ch) = small_bounds(kumo, w.scale_factor().unwrap_or(1.0));
    let _ = w.set_position(tauri::PhysicalPosition::new(x, y));
    let _ = w.set_size(tauri::PhysicalSize::new(cw as u32, ch as u32));
}

/// "Open in Chat": the small chat grows into the full chat, centred on its screen, eased over
/// `GROW_MS` while the page grows its header, buttons and input in step.
#[tauri::command]
pub fn chat_grow(app: AppHandle) {
    let Some(w) = app.get_webview_window(LABEL) else {
        return;
    };
    let (Ok(p), Ok(s), Ok(h)) = (w.outer_position(), w.outer_size(), w.hwnd()) else {
        return;
    };
    let scale = w.scale_factor().unwrap_or(1.0);
    let from = (p.x, p.y, s.width as i32, s.height as i32);
    let a = teko_pebble::window::work_area_at(p.x + from.2 / 2, p.y + from.3 / 2);
    let tw = ((FULL.0 * scale) as i32).min(a.right - a.left);
    let th = ((FULL.1 * scale) as i32).min(a.bottom - a.top);
    let to = (
        a.left + (a.right - a.left - tw) / 2,
        a.top + (a.bottom - a.top - th) / 2,
        tw,
        th,
    );
    let hwnd = h.0 as isize;
    std::thread::spawn(move || {
        let start = Instant::now();
        loop {
            let t = (start.elapsed().as_secs_f64() * 1000.0 / GROW_MS).min(1.0);
            let (x, y, cw, ch) = grow_step(from, to, t);
            teko_win::control::set_bounds(hwnd, x, y, cw, ch);
            if t >= 1.0 {
                break;
            }
            std::thread::sleep(Duration::from_millis(8));
        }
    });
}

/// The window's bounds `t` (0..=1) of the way from `from` to `to`, eased out (fast, then settling).
fn grow_step(from: (i32, i32, i32, i32), to: (i32, i32, i32, i32), t: f64) -> (i32, i32, i32, i32) {
    let e = 1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(3);
    let l = |a: i32, b: i32| a + ((b - a) as f64 * e).round() as i32;
    (
        l(from.0, to.0),
        l(from.1, to.1),
        l(from.2, to.2),
        l(from.3, to.3),
    )
}

/// The question a Kumo drop left for the window, once.
#[tauri::command]
pub fn chat_take_ask(chat: tauri::State<ChatState>) -> Option<Ask> {
    chat.ask.lock().unwrap_or_else(|e| e.into_inner()).take()
}

/// The dropped files as chat attachments: pictures and PDFs as they are, Office and text files
/// as their text, other pictures through OCR, a folder as its file list plus the text of its
/// first small text files. Err is a drop error code: no_text (nothing readable) or too_big.
/// With `any` (Ask anything) nothing is refused: what cannot be read goes as a list of paths,
/// kinds and sizes, so the person can still ask about it.
pub(crate) fn attachments_for(paths: &[PathBuf], any: bool) -> Result<Vec<AttachmentIn>, String> {
    let mut out = Vec::new();
    let mut other = Vec::new();
    for (i, p) in paths.iter().enumerate() {
        // with `any`, one place is kept for the list of the rest
        let got = if i < MAX_ATTACHMENTS - usize::from(any) {
            attachment_for(p)
        } else {
            Ok(None)
        };
        match got {
            Ok(Some(a)) => out.push(a),
            Err(e) if !any => return Err(e),
            _ if any => other.push(p),
            _ => {}
        }
    }
    if !other.is_empty() {
        let mut list = String::from(
            "Dropped items Kumo could not read:
",
        );
        for p in other {
            let kind = teko_core::drop::kind_of(p, p.is_dir());
            let size = std::fs::metadata(p).map(|m| m.len()).unwrap_or(0);
            list.push_str(&format!(
                "- {} ({kind:?}, {size} bytes)
",
                p.display()
            ));
        }
        out.push(AttachmentIn {
            kind: "text".into(),
            name: "Dropped items".into(),
            mime: None,
            data: cut_bytes(list, MAX_TEXT_BYTES),
            dur_ms: None,
            wave: None,
        });
    }
    if out.is_empty() {
        return Err("no_text".into());
    }
    Ok(out)
}

/// One dropped item as an attachment; None when there is nothing in it the chat can read.
fn attachment_for(p: &std::path::Path) -> Result<Option<AttachmentIn>, String> {
    use teko_core::drop::{kind_of, text_of, Kind};
    {
        let name: String = p
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default()
            .chars()
            .filter(|c| !c.is_control())
            .take(MAX_NAME_CHARS)
            .collect();
        let ext = p
            .extension()
            .map(|e| e.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        let text = |data: String| AttachmentIn {
            kind: "text".into(),
            name: name.clone(),
            mime: None,
            data: cut_bytes(data, MAX_TEXT_BYTES),
            dur_ms: None,
            wave: None,
        };
        let based = |kind: &str, mime: String, max: usize| -> Result<AttachmentIn, String> {
            let bytes = std::fs::read(p).map_err(|_| "failed".to_string())?;
            let data = base64(&bytes);
            if data.len() > max {
                return Err("too_big".into());
            }
            Ok(AttachmentIn {
                kind: kind.into(),
                name: name.clone(),
                mime: Some(mime),
                data,
                dur_ms: None,
                wave: None,
            })
        };
        let kind = kind_of(p, p.is_dir());
        let image_mime = match ext.as_str() {
            "png" => Some("image/png"),
            "jpg" | "jpeg" => Some("image/jpeg"),
            "webp" => Some("image/webp"),
            "gif" => Some("image/gif"),
            _ => None,
        };
        let a = match kind {
            Kind::Folder => Some(text(folder_text(p))),
            Kind::Img => match image_mime {
                Some(m) => Some(based("image", m.into(), MAX_IMAGE_B64)?),
                None => teko_win::ocr::recognize_file(p, None)
                    .ok()
                    .map(|t| t.text)
                    .filter(|t| !t.trim().is_empty())
                    .map(text),
            },
            Kind::Pdf => Some(based("pdf", "application/pdf".into(), MAX_PDF_B64)?),
            Kind::Doc if office::is_office(&ext) => std::fs::read(p)
                .ok()
                .and_then(|b| office::extract(&ext, &b).ok())
                .map(text),
            _ => text_of(p, kind).map(text),
        };
        Ok(a)
    }
}

/// A folder for the AI: its files (up to 200 names, with sizes) and the text of its first 10
/// small text files.
fn folder_text(dir: &std::path::Path) -> String {
    use teko_core::drop::{kind_of, text_of, Kind};
    let mut entries: Vec<std::fs::DirEntry> = std::fs::read_dir(dir)
        .map(|r| r.flatten().collect())
        .unwrap_or_default();
    entries.sort_by_key(|e| e.file_name());
    let name = dir
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let mut out = format!("Folder \"{name}\", {} items:\n", entries.len());
    for e in entries.iter().take(200) {
        let p = e.path();
        let size = e.metadata().map(|m| m.len()).unwrap_or(0);
        let n = e.file_name().to_string_lossy().into_owned();
        out.push_str(&if p.is_dir() {
            format!("- {n}/\n")
        } else {
            format!("- {n} ({size} bytes)\n")
        });
    }
    let mut read = 0;
    for e in &entries {
        let p = e.path();
        if read >= 10 || out.len() > MAX_TEXT_BYTES / 2 {
            break;
        }
        if p.is_file() && kind_of(&p, false) == Kind::Txt {
            if let Some(t) = text_of(&p, Kind::Txt) {
                let t: String = t.chars().take(8_000).collect();
                out.push_str(&format!(
                    "\n--- {} ---\n{t}\n",
                    e.file_name().to_string_lossy()
                ));
                read += 1;
            }
        }
    }
    out
}

/// The chat shortcut: hides the chat when it is the window in front, opens or raises it otherwise.
pub fn toggle_window(app: &AppHandle) {
    let in_front = app
        .get_webview_window(LABEL)
        .is_some_and(|w| w.is_visible().unwrap_or(false) && w.is_focused().unwrap_or(false));
    if in_front {
        chat_close(app.clone());
    } else {
        open_window(app);
    }
}

/// The page's own close button: the window hides and keeps its chat for the next open.
#[tauri::command]
pub fn chat_close(app: AppHandle) {
    if let Some(w) = app.get_webview_window(LABEL) {
        let _ = w.hide();
    }
}

/// Shows the chat on `id`. A window that is already open gets an event; a new one asks for the
/// thread when it loads.
pub(crate) fn open_thread(app: &AppHandle, id: i64) {
    let chat = app.state::<ChatState>();
    if app.get_webview_window(LABEL).is_some() {
        let _ = app.emit_to(LABEL, "chat://open", json!({ "id": id }));
    } else {
        *chat.pending.lock().unwrap_or_else(|e| e.into_inner()) = Some(id);
    }
    open_window(app);
}

// ---------- commands ----------

#[tauri::command]
pub fn chat_initial(chat: tauri::State<ChatState>) -> Option<i64> {
    chat.pending
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .take()
}

#[tauri::command]
pub fn chat_threads(
    chat: tauri::State<ChatState>,
    state: tauri::State<State>,
) -> Result<Vec<ThreadDto>, String> {
    let p = current_provider(&state);
    chat.with_store(|s| s.list_threads(200, 0))
        .map(|v| v.into_iter().map(|t| thread_dto(t, &p)).collect())
}

#[tauri::command]
pub fn chat_open(
    chat: tauri::State<ChatState>,
    state: tauri::State<State>,
    id: i64,
) -> Result<OpenDto, String> {
    let p = current_provider(&state);
    let (t, msgs) = chat
        .with_store(|s| s.thread(id))?
        .ok_or("That chat no longer exists.")?;
    Ok(OpenDto {
        thread: thread_dto(t, &p),
        messages: msgs
            .into_iter()
            .map(|m| MessageDto {
                id: m.id,
                role: m.role,
                content: m.content,
                attachments: m.attachments,
                created: m.created,
            })
            .collect(),
    })
}

#[tauri::command]
pub fn chat_search(chat: tauri::State<ChatState>, query: String) -> Result<Vec<HitDto>, String> {
    chat.with_store(|s| s.search(&query)).map(|v| {
        v.into_iter()
            .map(|h| HitDto {
                thread_id: h.thread_id,
                message_id: h.message_id,
                thread_title: h.thread_title,
                snippet: h.snippet,
                created: h.created,
            })
            .collect()
    })
}

#[tauri::command]
pub fn chat_rename(chat: tauri::State<ChatState>, id: i64, title: String) -> Result<(), String> {
    let title = title.trim();
    if title.is_empty() || title.chars().count() > 120 {
        return Err("Pick a title between 1 and 120 characters.".into());
    }
    chat.with_store(|s| s.rename_thread(id, title)).map(|_| ())
}

#[tauri::command]
pub fn chat_delete(chat: tauri::State<ChatState>, id: i64) -> Result<(), String> {
    chat.with_store(|s| s.delete_thread(id)).map(|_| ())
}

/// Deletes all chat history for good (the file is vacuumed).
#[tauri::command]
pub fn chat_wipe(app: AppHandle, chat: tauri::State<ChatState>) -> Result<(), String> {
    chat.with_store(|s| s.wipe_all())?;
    let _ = app.emit_to(LABEL, "chat://wiped", Value::Null);
    Ok(())
}

#[tauri::command]
pub fn chat_set_model(
    chat: tauri::State<ChatState>,
    state: tauri::State<State>,
    id: i64,
    model: String,
) -> Result<(), String> {
    let stored = stored_model(&current_provider(&state), &model);
    chat.with_store(|s| s.set_thread_model(id, &stored))
        .map(|_| ())
}

#[tauri::command]
pub fn chat_stop(chat: tauri::State<ChatState>, run: u64) {
    if let Some(t) = chat
        .runs
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .remove(&run)
    {
        t.cancel();
    }
}

#[derive(Clone, Serialize)]
struct ChatDelta<'a> {
    run: u64,
    text: &'a str,
}

#[derive(Clone, Serialize)]
struct ChatDone {
    run: u64,
    thread: i64,
    text: String,
    stopped: bool,
    /// Who answered when the chosen model or provider was busy or out of quota.
    note: Option<String>,
}

#[derive(Clone, Serialize)]
struct ChatFailed {
    run: u64,
    message: String,
}

/// What the chat window sends with a message.
#[derive(Deserialize)]
pub struct SendReq {
    /// The window's id for this answer; its events carry it.
    run: u64,
    /// None starts a new thread.
    thread: Option<i64>,
    text: String,
    attachments: Vec<AttachmentIn>,
    /// For a new thread: the model picked in the window ("" = default); None uses the settings'.
    model: Option<String>,
    /// For a new thread: its name (a Kumo drop's file); None names it from the message.
    #[serde(default)]
    title: Option<String>,
}

/// Saves the user's message, then streams the answer as `chat://delta|done|error` events tagged
/// with `run`. Returns the thread id (a new thread is made when `thread` is None). Errors are
/// codes the UI turns into words: no_key, empty, too_big, generic.
#[tauri::command]
pub fn chat_send(
    app: AppHandle,
    state: tauri::State<State>,
    chat: tauri::State<ChatState>,
    req: SendReq,
) -> Result<i64, String> {
    let SendReq {
        run,
        thread,
        text,
        attachments,
        model,
        title,
    } = req;
    let text = text.trim().to_string();
    if text.is_empty() && attachments.is_empty() {
        return Err("empty".into());
    }
    crate::sfx::play(&app, teko_core::sfx::Sfx::Send);
    validate_attachments(&attachments).map_err(String::from)?;
    let s = state.0.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let mut cfg = crate::bubble::ai_config(&s)?;

    // A new thread takes the model picked in the window ("" = default), else the settings'.
    let new_model = stored_model(&s.provider, model.as_deref().unwrap_or(&s.model));
    let (tid, history_turns, thread_model) = chat
        .with_store(|st| {
            let (t, earlier) = match thread {
                Some(id) => match st.thread(id)? {
                    Some((t, msgs)) => (t, msgs),
                    None => return Ok(None),
                },
                None => (
                    st.new_thread(
                        &title_from(
                            title
                                .as_deref()
                                .filter(|t| !t.trim().is_empty())
                                .unwrap_or_else(|| title_source(&text, &attachments)),
                        ),
                        &new_model,
                    )?,
                    vec![],
                ),
            };
            st.add_message(t.id, "user", &text, &descriptors(&attachments))?;
            let turns: Vec<Turn> = earlier
                .iter()
                .map(|m| Turn {
                    role: if m.role == "assistant" {
                        Role::Assistant
                    } else {
                        Role::User
                    },
                    text: message_text(&m.content, &m.attachments),
                })
                .collect();
            Ok(Some((t.id, turns, t.model)))
        })?
        .ok_or("generic")?;
    if let Some(m) = model_for(&thread_model, &s.provider) {
        cfg.model = m;
    }

    // The new message: its text, text files and voice transcripts inline, images and PDFs as parts.
    let mut now_text = text.clone();
    let mut parts = Vec::new();
    for a in &attachments {
        match a.kind.as_str() {
            "text" => now_text.push_str(&format!("\n\n[File: {}]\n{}", a.name, a.data)),
            "voice" => now_text.push_str(&format!("\n\n[Voice note]\n{}", a.data)),
            "pdf" => parts.push(Part::Document {
                mime: "application/pdf".into(),
                name: a.name.clone(),
                data_b64: a.data.clone(),
            }),
            _ => parts.push(Part::Image {
                mime: a.mime.clone().unwrap_or_default(),
                data_b64: a.data.clone(),
            }),
        }
    }
    let mut turns = history_turns;
    turns.push(Turn {
        role: Role::User,
        text: now_text.trim_start().to_string(),
    });
    let turns = trim_context(turns, MAX_CONTEXT_MSGS, MAX_CONTEXT_CHARS);
    let last = turns.len().saturating_sub(1);
    let messages: Vec<Message> = turns
        .into_iter()
        .enumerate()
        .map(|(i, t)| {
            let mut content = vec![Part::Text(t.text)];
            if i == last {
                content.extend(parts.clone());
            }
            Message {
                role: t.role,
                content,
            }
        })
        .collect();
    let mut system = SYSTEM.to_string();
    let used = crate::memory::apply(&s, &text, &mut system);
    if !used.is_empty() {
        let _ = app.emit_to(
            LABEL,
            "chat://memories",
            serde_json::json!({ "run": run, "items": used }),
        );
    }
    let req = ChatRequest {
        system: Some(system),
        messages,
    };

    let token = CancellationToken::new();
    chat.runs
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(run, token.clone());
    let lang = s.ui_lang;
    tauri::async_runtime::spawn(async move {
        let acc = std::sync::Arc::new(Mutex::new(String::new()));
        let acc2 = acc.clone();
        let app2 = app.clone();
        let res = stream_resilient(&cfg, &req, &token, |d| {
            acc2.lock().unwrap_or_else(|e| e.into_inner()).push_str(d);
            let _ = app2.emit_to(LABEL, "chat://delta", ChatDelta { run, text: d });
        })
        .await;
        let note = res
            .as_ref()
            .ok()
            .and_then(|a| a.fallback_note(cfg.provider));
        let res = res.map(|a| a.text);
        let chat = app.state::<ChatState>();
        chat.runs
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&run);
        let (answer, stopped) = match res {
            Ok(t) => (Some(t.trim().to_string()), false),
            Err(AiError::Cancelled) => (
                Some(
                    acc.lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .trim()
                        .to_string(),
                ),
                true,
            ),
            Err(e) => {
                log(&format!("chat ai error: {e:?}"));
                crate::sfx::play(&app, teko_core::sfx::Sfx::Oops);
                let message = e.user_message(&lang);
                let _ = app.emit_to(LABEL, "chat://error", ChatFailed { run, message });
                (None, false)
            }
        };
        if let Some(text) = answer {
            if !text.is_empty() {
                if let Err(e) =
                    chat.with_store(|st| st.add_message(tid, "assistant", &text, &Value::Null))
                {
                    let _ = app.emit_to(LABEL, "chat://error", ChatFailed { run, message: e });
                    return;
                }
            }
            if !stopped {
                crate::sfx::play(&app, teko_core::sfx::Sfx::Receive);
            }
            let _ = app.emit_to(
                LABEL,
                "chat://done",
                ChatDone {
                    run,
                    thread: tid,
                    text,
                    stopped,
                    note,
                },
            );
        }
    });
    Ok(tid)
}

/// A screenshot of every monitor for the composer. Hides the chat window while it takes the
/// picture. Only runs when the user presses the button; nothing is sent until they press Send.
#[tauri::command]
pub async fn chat_screenshot(app: AppHandle) -> Result<AttachmentIn, String> {
    let shot = tauri::async_runtime::spawn_blocking(move || {
        let win = app.get_webview_window(LABEL);
        if let Some(w) = &win {
            let _ = w.hide();
        }
        std::thread::sleep(Duration::from_millis(300));
        let img = teko_win::screen::capture_virtual_screen();
        if let Some(w) = &win {
            let _ = w.show();
            let _ = w.set_focus();
        }
        img
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| {
        log(&format!("screenshot failed: {e}"));
        "Teko could not capture the screen.".to_string()
    })?;
    let mut edge = SHOT_EDGE;
    loop {
        let small = teko_win::screen::downscale(&shot, edge);
        let png = teko_win::screen::encode_png(&small).map_err(|e| e.to_string())?;
        if png.len() <= SHOT_MAX_BYTES || edge <= 640 {
            return Ok(AttachmentIn {
                kind: "image".into(),
                name: "screenshot.png".into(),
                mime: Some("image/png".into()),
                data: base64(&png),
                dur_ms: None,
                wave: None,
            });
        }
        edge = edge * 3 / 4;
    }
}

/// A Word, PowerPoint or Excel file from the window (base64) as a text attachment. Errors are UI
/// codes: too_big, empty_file, unreadable.
#[tauri::command]
pub async fn chat_read_file(name: String, data: String) -> Result<AttachmentIn, String> {
    if data.len() > MAX_OFFICE_B64 {
        return Err("too_big".into());
    }
    let ext = name
        .rsplit_once('.')
        .map(|(_, e)| e.to_ascii_lowercase())
        .unwrap_or_default();
    let text = tauri::async_runtime::spawn_blocking(move || {
        let bytes = office::decode_base64(&data).ok_or(OfficeError::Broken)?;
        office::extract(&ext, &bytes)
    })
    .await
    .map_err(|_| "unreadable".to_string())?
    .map_err(|e| {
        match e {
            OfficeError::Empty => "empty_file",
            _ => "unreadable",
        }
        .to_string()
    })?;
    Ok(AttachmentIn {
        kind: "text".into(),
        name,
        mime: None,
        data: cut_bytes(text, MAX_TEXT_BYTES),
        dur_ms: None,
        wave: None,
    })
}

/// `s` cut to at most `max` bytes on a character boundary.
fn cut_bytes(mut s: String, max: usize) -> String {
    if s.len() > max {
        let mut i = max;
        while !s.is_char_boundary(i) {
            i -= 1;
        }
        s.truncate(i);
    }
    s
}

/// Opens the microphone for a voice note. The level goes to the window as `chat://level` about
/// 20 times a second. Errors are UI codes (`err.<code>`): voice_provider, no_key, no_mic,
/// mic_blocked, mic_muted, mic_failed.
#[tauri::command]
pub async fn chat_rec_start(app: AppHandle) -> Result<(), String> {
    let s = app
        .state::<State>()
        .0
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone();
    if s.provider != "gemini" {
        return Err("voice_provider".into());
    }
    if crate::bubble::needs_key(&s.provider) {
        return Err("no_key".into());
    }
    let device = (!s.mic.is_empty()).then(|| s.mic.clone());
    let app2 = app.clone();
    let rec = tauri::async_runtime::spawn_blocking(move || {
        let meter = |app: AppHandle| {
            move |level: f32| {
                let _ = app.emit_to(LABEL, "chat://level", level);
            }
        };
        // A chosen microphone that is gone falls back to the default.
        Recorder::start(device.clone(), meter(app2.clone())).or_else(|e| match (&device, &e) {
            (Some(_), AudioError::NoMicrophone) => Recorder::start(None, meter(app2)),
            _ => Err(e),
        })
    })
    .await
    .map_err(|_| "mic_failed".to_string())?
    .map_err(|e| {
        log(&format!("chat voice note: microphone failed: {e:?}"));
        crate::voice::mic_notice(&e).to_string()
    })?;
    *app.state::<ChatState>()
        .rec
        .lock()
        .unwrap_or_else(|e| e.into_inner()) = Some((rec, Instant::now()));
    Ok(())
}

#[derive(Serialize)]
pub struct VoiceNote {
    transcript: String,
    dur_ms: u32,
    /// The recording as base64 WAV, for playing it back in this window only.
    audio: String,
}

/// Stops the voice note and writes down what was said. Errors: no_speech, a microphone code, or
/// the AI's own words.
#[tauri::command]
pub async fn chat_rec_stop(app: AppHandle) -> Result<VoiceNote, String> {
    let taken = app
        .state::<ChatState>()
        .rec
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .take();
    let Some((rec, started)) = taken else {
        return Err("generic".into());
    };
    let dur_ms = u32::try_from(started.elapsed().as_millis()).unwrap_or(MAX_VOICE_MS);
    let wav = tauri::async_runtime::spawn_blocking(move || rec.stop())
        .await
        .map_err(|_| "mic_failed".to_string())?
        .map_err(|e| crate::voice::mic_notice(&e).to_string())?;
    if crate::voice::too_short(wav.len()) {
        return Err("no_speech".into());
    }
    let transcript = crate::voice::transcribe(&app, &wav).await?;
    Ok(VoiceNote {
        transcript: transcript.chars().take(MAX_VOICE_CHARS).collect(),
        dur_ms: dur_ms.min(MAX_VOICE_MS),
        audio: base64(&wav),
    })
}

/// The person's mascot in each mood the chat shows, as SVG markup Teko draws itself.
#[tauri::command]
pub fn chat_mascot(state: tauri::State<State>) -> HashMap<&'static str, String> {
    use teko_pebble::Mood;
    let id = state
        .0
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .pebble_mascot
        .clone();
    let m = teko_pebble::Mascot::from_id(&id);
    [
        ("idle", Mood::Idle),
        ("listening", Mood::Listening),
        ("thinking", Mood::Thinking),
        ("happy", Mood::Happy),
        ("oops", Mood::Oops),
    ]
    .into_iter()
    .map(|(k, mood)| (k, teko_pebble::mood::mood_svg(m, mood, (0, 0), false)))
    .collect()
}

/// Throws the voice note away.
#[tauri::command]
pub fn chat_rec_cancel(chat: tauri::State<ChatState>) {
    chat.rec.lock().unwrap_or_else(|e| e.into_inner()).take();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn turn(role: Role, text: &str) -> Turn {
        Turn {
            role,
            text: text.into(),
        }
    }

    #[test]
    fn title_is_first_line_cut_at_48() {
        assert_eq!(title_from("  \n Plan my trip\nto Rome"), "Plan my trip");
        assert_eq!(title_from(""), "New chat");
        assert_eq!(title_from(&"é".repeat(60)), format!("{}…", "é".repeat(48)));
        assert_eq!(title_from(&"a".repeat(48)), "a".repeat(48));
    }

    #[test]
    fn model_is_tied_to_its_provider() {
        assert_eq!(stored_model("gemini", " m1 "), "gemini|m1");
        assert_eq!(stored_model("gemini", "  "), "");
        assert_eq!(model_for("gemini|m1", "gemini"), Some("m1".into()));
        assert_eq!(model_for("gemini|m1", "openai"), None);
        assert_eq!(
            model_for("ollama|llama3.2:latest", "ollama"),
            Some("llama3.2:latest".into())
        );
        assert_eq!(model_for("", "gemini"), None);
        assert_eq!(model_for("gemini|", "gemini"), None);
    }

    #[test]
    fn trim_keeps_newest_starts_with_user_and_keeps_a_huge_last_turn() {
        let t = vec![
            turn(Role::User, "a"),
            turn(Role::Assistant, "b"),
            turn(Role::User, "c"),
            turn(Role::Assistant, "d"),
            turn(Role::User, "e"),
        ];
        assert_eq!(trim_context(t.clone(), 40, 1000), t);
        // 3 newest are e, d, c: starts at user c.
        let k = trim_context(t.clone(), 3, 1000);
        assert_eq!(
            k.iter().map(|x| x.text.as_str()).collect::<Vec<_>>(),
            ["c", "d", "e"]
        );
        // 2 newest are d, e: the leading assistant turn goes, leaving e.
        let k = trim_context(t, 2, 1000);
        assert_eq!(k, vec![turn(Role::User, "e")]);
        let big = vec![turn(Role::User, "x"), turn(Role::User, &"y".repeat(500))];
        assert_eq!(
            trim_context(big, 40, 100).len(),
            1,
            "the last turn is never dropped"
        );
    }

    #[test]
    fn stored_messages_carry_text_files_and_note_images() {
        let att =
            json!([{"kind":"text","name":"a.txt","text":"hello"},{"kind":"image","name":"s.png"}]);
        let t = message_text("see", &att);
        assert!(t.contains("[File: a.txt]\nhello") && t.contains("[An image was attached: s.png]"));
        assert_eq!(message_text("plain", &Value::Null), "plain");
    }

    #[test]
    fn the_small_chat_sits_on_kumos_inner_side_and_grows_eased() {
        let a = teko_pebble::window::primary_work_area();
        let kumo = teko_core::dock::Rect {
            left: a.right - 100,
            top: a.bottom - 100,
            right: a.right - 20,
            bottom: a.bottom - 20,
        };
        let (x, y, w, h) = small_bounds(Some(kumo), 1.0);
        assert_eq!((w, h), (400, 540));
        assert_eq!(
            x + w,
            kumo.right,
            "right-aligned with Kumo in a right corner"
        );
        assert_eq!(y + h, kumo.top, "just above Kumo");
        let (x, y, ..) = small_bounds(None, 1.0);
        assert!(x >= a.left && y >= a.top);

        let from = (100, 200, 400, 540);
        let to = (500, 100, 760, 700);
        assert_eq!(grow_step(from, to, 0.0), from);
        assert_eq!(grow_step(from, to, 1.0), to);
        assert_eq!(grow_step(from, to, 7.0), to);
        let mid = grow_step(from, to, 0.5);
        assert!(
            mid.2 > 400 + (760 - 400) / 2,
            "eased out: past halfway at half time"
        );
    }

    #[test]
    fn dropped_files_become_chat_attachments() {
        let dir = std::env::temp_dir().join(format!("teko-chat-drop-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        struct D(std::path::PathBuf);
        impl D {
            fn path(&self) -> &std::path::Path {
                &self.0
            }
        }
        let d = D(dir);
        std::fs::write(d.path().join("notes.txt"), "buy milk").unwrap();
        std::fs::write(d.path().join("pic.png"), [0x89, b'P', b'N', b'G']).unwrap();
        std::fs::write(d.path().join("song.mp3"), [1, 2, 3]).unwrap();
        std::fs::create_dir(d.path().join("sub")).unwrap();
        let got = attachments_for(
            &[
                d.path().join("notes.txt"),
                d.path().join("pic.png"),
                d.path().to_path_buf(),
            ],
            false,
        )
        .unwrap();
        assert_eq!(got[0].kind, "text");
        assert_eq!(got[0].data, "buy milk");
        assert_eq!(got[1].kind, "image");
        assert_eq!(got[1].mime.as_deref(), Some("image/png"));
        assert!(
            got[2].data.contains("- sub/") && got[2].data.contains("--- notes.txt ---\nbuy milk")
        );
        assert!(validate_attachments(&got).is_ok());
        assert_eq!(
            attachments_for(&[d.path().join("song.mp3")], false).unwrap_err(),
            "no_text"
        );
        // Ask anything takes what it cannot read as a list, so the person can still ask
        let any = attachments_for(
            &[d.path().join("song.mp3"), d.path().join("notes.txt")],
            true,
        )
        .unwrap();
        assert_eq!(any.len(), 2);
        assert_eq!(any[0].data, "buy milk");
        assert_eq!(any[1].name, "Dropped items");
        assert!(any[1].data.contains("song.mp3 (Audio, 3 bytes)"));
        assert!(validate_attachments(&any).is_ok());
        let many: Vec<_> = (0..9).map(|_| d.path().join("notes.txt")).collect();
        let got = attachments_for(&many, true).unwrap();
        assert_eq!(
            got.len(),
            MAX_ATTACHMENTS,
            "five read, the rest listed in the sixth"
        );
        std::fs::remove_dir_all(d.path()).unwrap();
    }

    #[test]
    fn base64_matches_rfc_4648_vectors() {
        for (i, o) in [
            ("", ""),
            ("f", "Zg=="),
            ("fo", "Zm8="),
            ("foo", "Zm9v"),
            ("foob", "Zm9vYg=="),
            ("fooba", "Zm9vYmE="),
            ("foobar", "Zm9vYmFy"),
        ] {
            assert_eq!(base64(i.as_bytes()), o);
        }
    }

    fn att(kind: &str, name: &str, mime: Option<&str>, data: &str) -> AttachmentIn {
        AttachmentIn {
            kind: kind.into(),
            name: name.into(),
            mime: mime.map(String::from),
            data: data.into(),
            dur_ms: None,
            wave: None,
        }
    }

    fn voice(text: &str) -> AttachmentIn {
        AttachmentIn {
            dur_ms: Some(4200),
            wave: Some(vec![10, 80, 40]),
            ..att("voice", "Voice note", None, text)
        }
    }

    #[test]
    fn pdfs_and_voice_notes_are_checked() {
        let pdf = |mime, data: &str| att("pdf", "r.pdf", mime, data);
        assert!(validate_attachments(&[pdf(Some("application/pdf"), "JVBE")]).is_ok());
        assert_eq!(validate_attachments(&[pdf(None, "JVBE")]), Err("generic"));
        assert_eq!(
            validate_attachments(&[pdf(Some("application/pdf"), "%PDF")]),
            Err("generic")
        );
        let big = pdf(Some("application/pdf"), &"A".repeat(MAX_PDF_B64 + 4));
        assert_eq!(validate_attachments(&[big]), Err("too_big"));
        assert!(validate_attachments(&[voice("call mum")]).is_ok());
        assert_eq!(validate_attachments(&[voice("  ")]), Err("generic"));
        let long = AttachmentIn {
            wave: Some(vec![1; MAX_WAVE_BARS + 1]),
            ..voice("x")
        };
        assert_eq!(validate_attachments(&[long]), Err("generic"));
        let slow = AttachmentIn {
            dur_ms: Some(MAX_VOICE_MS + 1),
            ..voice("x")
        };
        assert_eq!(validate_attachments(&[slow]), Err("generic"));
    }

    #[test]
    fn pdfs_and_voice_notes_are_stored_without_bytes_and_read_back() {
        let d = descriptors(&[
            att("pdf", "r.pdf", Some("application/pdf"), "JVBE"),
            voice("call mum"),
        ]);
        assert_eq!(
            d,
            json!([{"kind":"pdf","name":"r.pdf"},
                   {"kind":"voice","name":"Voice note","text":"call mum","dur_ms":4200,"wave":[10,80,40]}])
        );
        assert_eq!(
            message_text("", &d),
            "[A PDF was attached: r.pdf]

[Voice note]
call mum"
        );
    }

    #[test]
    fn a_new_thread_is_named_by_text_then_voice_then_file() {
        let list = [
            att("pdf", "r.pdf", Some("application/pdf"), "JVBE"),
            voice("call mum"),
        ];
        assert_eq!(title_source("hi", &list), "hi");
        assert_eq!(title_source(" ", &list), "call mum");
        assert_eq!(title_source("", &list[..1]), "r.pdf");
        assert_eq!(title_source("", &[]), "");
        assert_eq!(
            drop_title(&[PathBuf::from(r"C:\work\video-studio")]),
            "video-studio"
        );
        let two = [
            PathBuf::from(r"C:\a\notes.txt"),
            PathBuf::from(r"C:\a\b.pdf"),
        ];
        assert_eq!(drop_title(&two), "notes.txt +1");
        assert_eq!(drop_title(&[]), "");
    }

    #[test]
    fn cut_bytes_keeps_whole_characters() {
        assert_eq!(cut_bytes("héllo".into(), 2), "h");
        assert_eq!(cut_bytes("héllo".into(), 3), "hé");
        assert_eq!(cut_bytes("abc".into(), 10), "abc");
    }

    #[test]
    fn attachments_are_checked() {
        assert!(validate_attachments(&[]).is_ok());
        assert!(validate_attachments(&[att("image", "a.png", Some("image/png"), "AAAA")]).is_ok());
        assert!(validate_attachments(&[att("text", "a.txt", None, "hi")]).is_ok());
        assert_eq!(
            validate_attachments(&[att("image", "a.svg", Some("image/svg+xml"), "AAAA")]),
            Err("generic")
        );
        assert_eq!(
            validate_attachments(&[att("image", "a.png", Some("image/png"), "not base64!")]),
            Err("generic")
        );
        assert_eq!(
            validate_attachments(&[att("exe", "a", None, "")]),
            Err("generic")
        );
        assert_eq!(
            validate_attachments(&[att("text", "bad\nname", None, "x")]),
            Err("generic")
        );
        assert_eq!(
            validate_attachments(&[att("text", "big", None, &"x".repeat(MAX_TEXT_BYTES + 1))]),
            Err("too_big")
        );
        let img = att(
            "image",
            "i.png",
            Some("image/png"),
            &"A".repeat(MAX_IMAGE_B64 + 4),
        );
        assert_eq!(validate_attachments(&[img]), Err("too_big"));
        let many: Vec<_> = (0..=MAX_ATTACHMENTS)
            .map(|_| att("text", "a", None, "x"))
            .collect();
        assert_eq!(validate_attachments(&many), Err("too_big"));
    }

    #[test]
    fn stored_descriptors_drop_image_bytes_and_keep_text() {
        let d = descriptors(&[
            att("image", "i.png", Some("image/png"), "AAAA"),
            att("text", "n.txt", None, "body"),
        ]);
        assert_eq!(
            d,
            json!([{"kind":"image","name":"i.png"},{"kind":"text","name":"n.txt","text":"body"}])
        );
    }
}
