//! Clipboard history (#85), the app side: a watcher that keeps text copies while the setting is
//! on, and the Finder's Clipboard mode (search, copy back, wipe). Everything stays in
//! `%APPDATA%\Teko\clipboard.db`; only a described search sends the newest items to the AI.

use std::sync::Mutex;
use std::time::Duration;

use serde::Serialize;
use tauri::{AppHandle, Manager};
use teko_ai::{stream_resilient, CancellationToken, ChatRequest, Message, Part, Role};
use teko_core::cliphist::{self, Item, Store};

use crate::{log, State};

static STORE: Mutex<Option<Store>> = Mutex::new(None);

fn with<T>(f: impl FnOnce(&Store) -> cliphist::Result<T>) -> Result<T, String> {
    let mut g = STORE.lock().unwrap_or_else(|e| e.into_inner());
    if g.is_none() {
        *g = Some(Store::open(&cliphist::default_path()).map_err(|e| {
            log(&format!("clipboard history open failed: {e}"));
            "Teko could not open its clipboard history.".to_string()
        })?);
    }
    f(g.as_ref().expect("opened above")).map_err(|e| {
        log(&format!("clipboard history error: {e}"));
        "Teko could not read or save its clipboard history.".to_string()
    })
}

fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

fn on(app: &AppHandle) -> bool {
    app.state::<State>()
        .0
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clip_history
}

/// Watches the clipboard's change counter (no hook) and keeps each new text copy while on.
/// shortcut: Teko's own selection capture copies and restores within ~100 ms; a 900 ms poll
/// usually sees the restored text, which only moves an existing item up.
pub fn start(app: &AppHandle) {
    let app = app.clone();
    std::thread::spawn(move || {
        let mut seen = teko_win::clipboard::sequence();
        loop {
            std::thread::sleep(Duration::from_millis(900));
            let now_seq = teko_win::clipboard::sequence();
            if now_seq == seen {
                continue;
            }
            seen = now_seq;
            if !on(&app) {
                continue;
            }
            let Ok(Some(text)) = teko_win::clipboard::get_text() else {
                continue;
            };
            let exe =
                teko_win::foreground::process_name(teko_win::foreground::get()).unwrap_or_default();
            if cliphist::keep(&text, teko_win::clipboard::marked_private(), &exe) {
                let _ = with(|s| s.add(&text, now()));
            }
        }
    });
}

#[derive(Serialize)]
pub struct ClipFound {
    items: Vec<Item>,
    /// "off" (history is off), "ai_failed", "no_key" or "".
    note: &'static str,
}

/// Plain words search on this PC; `describe` asks the AI to pick by meaning among the newest.
#[tauri::command]
pub async fn clip_search(
    app: AppHandle,
    text: String,
    describe: bool,
) -> Result<ClipFound, String> {
    if !on(&app) {
        return Ok(ClipFound {
            items: Vec::new(),
            note: "off",
        });
    }
    let all = with(|s| s.list())?;
    let t = now();
    if !describe {
        return Ok(ClipFound {
            items: cliphist::search(&all, &text, t),
            note: "",
        });
    }
    let s = app
        .state::<State>()
        .0
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone();
    let Ok(cfg) = crate::bubble::ai_config(&s) else {
        return Ok(ClipFound {
            items: cliphist::search(&all, &text, t),
            note: "no_key",
        });
    };
    let (system, user) = cliphist::ai_prompt(&all, &text, t);
    let req = ChatRequest {
        system: Some(system),
        messages: vec![Message {
            role: Role::User,
            content: vec![Part::Text(user)],
        }],
    };
    match stream_resilient(&cfg, &req, &CancellationToken::new(), |_| {}).await {
        Ok(a) => Ok(ClipFound {
            items: cliphist::ai_pick(&all, &a.text),
            note: "",
        }),
        Err(e) => {
            log(&format!("clipboard ai search failed: {e:?}"));
            Ok(ClipFound {
                items: cliphist::search(&all, &text, t),
                note: "ai_failed",
            })
        }
    }
}

/// Puts an item back on the clipboard, ready to paste.
#[tauri::command]
pub fn clip_copy(id: i64) -> Result<(), String> {
    let text = with(|s| s.get(id))?.ok_or("gone")?;
    teko_win::clipboard::set_text(&text).map_err(|_| "busy".to_string())
}

#[tauri::command]
pub fn clip_wipe() -> Result<(), String> {
    with(|s| s.wipe_all())
}
