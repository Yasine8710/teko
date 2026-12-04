//! The person's phone, through their own Telegram bot (conversation takeover). The person makes
//! a bot with BotFather and pastes its token in Settings > Conversations; it is kept in
//! Credential Manager and never shown or logged. They send "/start <code>" to the bot once:
//! that chat is the only one Teko ever talks to or listens to. A long poll (`getUpdates`) hears
//! the pairing, the buttons under Teko's notifications and the person's typed answers.

use crate::{log, State};
use serde::Serialize;
use serde_json::{json, Value};
use std::sync::atomic::{AtomicU64, Ordering::SeqCst};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;
use tauri::{AppHandle, Manager};
use teko_core::convo::{self, Button, Heard};
use teko_core::settings as settings_file;
use teko_win::keys;

/// The Credential Manager entry for the bot token.
const ENTRY: &str = "telegram";
/// A long poll waits this long on Telegram's side for something to happen (seconds).
const POLL_S: u64 = 25;

/// The running poller's number: a new token or Forget makes the old one stop.
static GEN: AtomicU64 = AtomicU64::new(0);
/// The bot's @name, once Telegram told us.
static BOT: Mutex<Option<String>> = Mutex::new(None);

fn token() -> Option<String> {
    keys::get(keys::SERVICE, ENTRY).ok().flatten()
}

/// This run's pairing code, shown in Settings.
fn code() -> &'static str {
    static CODE: OnceLock<String> = OnceLock::new();
    CODE.get_or_init(|| {
        let seed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(7, |d| d.as_nanos() as u64);
        convo::pairing_code(seed)
    })
}

fn chat(app: &AppHandle) -> i64 {
    app.state::<State>()
        .0
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .convo_tg_chat
}

fn set_chat(app: &AppHandle, id: i64) {
    let snapshot = {
        let st = app.state::<State>();
        let mut s = st.0.lock().unwrap_or_else(|e| e.into_inner());
        s.convo_tg_chat = id;
        s.clone()
    };
    if let Err(e) = settings_file::save(&settings_file::default_path(), &snapshot) {
        log(&format!("telegram: could not save the pairing: {e}"));
    }
}

/// One Bot API call. Telegram's own words come back when it says no.
async fn call(token: &str, method: &str, args: Value, wait: Duration) -> Result<Value, String> {
    let v = teko_ai::post_json(&convo::api_url(token, method), &args, wait)
        .await
        .map_err(|_| "I couldn't reach Telegram. Check your connection.".to_string())?;
    if v["ok"].as_bool() == Some(true) {
        Ok(v["result"].clone())
    } else {
        Err(v["description"]
            .as_str()
            .unwrap_or("Telegram refused.")
            .to_string())
    }
}

#[derive(Serialize)]
pub struct TgStatus {
    /// A token is saved.
    linked: bool,
    /// The bot's @name ("" until Telegram answered).
    bot: String,
    /// The person's chat is paired.
    paired: bool,
    /// What to send the bot: "/start <code>".
    code: String,
}

#[tauri::command]
pub fn tg_status(app: AppHandle) -> TgStatus {
    TgStatus {
        linked: token().is_some(),
        bot: BOT
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
            .unwrap_or_default(),
        paired: chat(&app) != 0,
        code: code().to_string(),
    }
}

/// Checks the token with Telegram (getMe), saves it, and starts listening for the pairing.
/// Returns the bot's @name. A new bot forgets the old pairing.
#[tauri::command]
pub async fn tg_set_token(app: AppHandle, token: String) -> Result<String, String> {
    let token = token.trim().to_string();
    if !convo::token_ok(&token) {
        return Err("That doesn't look like a bot token from BotFather.".into());
    }
    let me = call(&token, "getMe", json!({}), Duration::from_secs(15)).await?;
    let bot = me["username"].as_str().unwrap_or_default().to_string();
    keys::set(keys::SERVICE, ENTRY, &token)
        .map_err(|_| "Windows could not save the bot token.".to_string())?;
    *BOT.lock().unwrap_or_else(|e| e.into_inner()) = Some(bot.clone());
    set_chat(&app, 0);
    start(&app);
    Ok(bot)
}

/// Forgets the bot and the pairing; Teko stops listening.
#[tauri::command]
pub fn tg_forget(app: AppHandle) -> Result<(), String> {
    GEN.fetch_add(1, SeqCst);
    keys::delete(keys::SERVICE, ENTRY)
        .map_err(|_| "Windows could not remove the bot token.".to_string())?;
    *BOT.lock().unwrap_or_else(|e| e.into_inner()) = None;
    set_chat(&app, 0);
    Ok(())
}

/// Sends a test notification to the paired phone.
#[tauri::command]
pub async fn tg_test(app: AppHandle) -> Result<(), String> {
    notify(
        &app,
        "Teko here. This is how I'll tell you about your conversations.",
        &[],
    )
    .await
    .map(|_| ())
}

/// Sends `words` (with buttons) to the person's phone. Returns Telegram's message id, which a
/// typed answer on the phone points back to.
pub async fn notify(app: &AppHandle, words: &str, buttons: &[Button<'_>]) -> Result<i64, String> {
    let token = token().ok_or("Link your Telegram bot in Settings > Conversations first.")?;
    let to = chat(app);
    if to == 0 {
        return Err(format!(
            "Send /start {} to your bot on your phone first.",
            code()
        ));
    }
    let sent = call(
        &token,
        "sendMessage",
        convo::send_body(to, words, buttons),
        Duration::from_secs(15),
    )
    .await?;
    Ok(sent["message_id"].as_i64().unwrap_or(0))
}

/// Sends a file from this PC to the paired phone (voice/phone command "send me my CV").
pub async fn send_document(app: &AppHandle, path: &std::path::Path) -> Result<(), String> {
    let token = token().ok_or("Link your Telegram bot in Settings > Conversations first.")?;
    let to = chat(app);
    if to == 0 {
        return Err("Link your phone in Settings > Conversations first.".into());
    }
    let size = std::fs::metadata(path)
        .map_err(|_| "I couldn't read that file.")?
        .len();
    if size > convo::MAX_DOCUMENT {
        return Err("That file is over 45 MB, too big for Telegram.".into());
    }
    let bytes = std::fs::read(path).map_err(|_| "I couldn't read that file.")?;
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("file");
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let boundary = format!("teko-{nanos:x}");
    let (ct, body) = convo::document_form(to, name, &bytes, &boundary);
    let v = teko_ai::post_body(
        &convo::api_url(&token, "sendDocument"),
        &ct,
        body,
        Duration::from_secs(120),
    )
    .await
    .map_err(|_| "I couldn't reach Telegram. Check your connection.".to_string())?;
    if v["ok"].as_bool() == Some(true) {
        Ok(())
    } else {
        Err(v["description"]
            .as_str()
            .unwrap_or("Telegram refused the file.")
            .to_string())
    }
}

/// Starts (or restarts) listening to the bot when a token is saved. Returns at once.
pub fn start(app: &AppHandle) {
    let Some(token) = token() else {
        return;
    };
    let gen = GEN.fetch_add(1, SeqCst) + 1;
    let app = app.clone();
    tauri::async_runtime::spawn(async move { listen(app, gen, token).await });
}

async fn listen(app: AppHandle, gen: u64, token: String) {
    if BOT.lock().unwrap_or_else(|e| e.into_inner()).is_none() {
        if let Ok(me) = call(&token, "getMe", json!({}), Duration::from_secs(15)).await {
            *BOT.lock().unwrap_or_else(|e| e.into_inner()) =
                me["username"].as_str().map(str::to_string);
        }
    }
    let mut offset = 0i64;
    while GEN.load(SeqCst) == gen {
        let args = json!({"offset": offset, "timeout": POLL_S, "allowed_updates": ["message", "callback_query"]});
        let got = teko_ai::post_json(
            &convo::api_url(&token, "getUpdates"),
            &args,
            Duration::from_secs(POLL_S + 10),
        )
        .await;
        let v = match got {
            Ok(v) if v["ok"].as_bool() == Some(true) => v,
            Ok(v) => {
                log(&format!(
                    "telegram: poll refused ({})",
                    v["error_code"].as_i64().unwrap_or(0)
                ));
                tokio::time::sleep(Duration::from_secs(30)).await;
                continue;
            }
            Err(_) => {
                tokio::time::sleep(Duration::from_secs(5)).await;
                continue;
            }
        };
        if GEN.load(SeqCst) != gen {
            return;
        }
        let (heard, next) = convo::read_updates(&v, offset);
        offset = next;
        if let Some(id) = convo::paired_by(&heard, code()) {
            set_chat(&app, id);
            log("telegram: phone paired");
            let _ = notify(&app, "Linked. Teko will tell you here when someone writes to you and when a conversation it handles is done. You can also write orders here, like \"lock the PC\" or \"send me my CV\".", &[]).await;
        }
        let mine = chat(&app);
        for h in heard {
            if let Heard::Button { query, .. } = &h {
                // Stops the spinner on the phone, whoever pressed.
                let _ = call(
                    &token,
                    "answerCallbackQuery",
                    json!({"callback_query_id": query}),
                    Duration::from_secs(10),
                )
                .await;
            }
            let from = match &h {
                Heard::Start { chat, .. }
                | Heard::Button { chat, .. }
                | Heard::Words { chat, .. } => *chat,
            };
            // Only the paired chat is ever heard.
            if mine != 0 && from == mine && !matches!(h, Heard::Start { .. }) {
                crate::convo::heard(&app, h);
            }
        }
    }
}
