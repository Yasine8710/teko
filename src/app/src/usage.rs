//! The usage meter (#78): every answered AI request is counted per provider for today in
//! `%APPDATA%\Teko\usage.json` (on this PC only), shown in Settings > AI, and a notification
//! says once a day when the chosen provider nears the daily limit the person set.

use std::collections::BTreeMap;
use std::sync::{Mutex, OnceLock};

use tauri::{AppHandle, Manager};
use tauri_plugin_notification::NotificationExt;
use teko_ai::Provider;
use teko_core::usage::{self, Count, Usage};

use crate::{log, State};

static APP: OnceLock<AppHandle> = OnceLock::new();
static USAGE: Mutex<Option<Usage>> = Mutex::new(None);

pub fn init(app: &AppHandle) {
    let _ = APP.set(app.clone());
    teko_ai::on_answered(record);
}

fn id(p: Provider) -> &'static str {
    match p {
        Provider::Gemini => "gemini",
        Provider::Anthropic => "anthropic",
        Provider::OpenAI => "openai",
        Provider::Ollama => "ollama",
        Provider::Compatible => "compatible",
    }
}

fn with<T>(f: impl FnOnce(&mut Usage) -> T) -> T {
    let mut g = USAGE.lock().unwrap_or_else(|e| e.into_inner());
    let u = g.get_or_insert_with(|| usage::load(&usage::default_path()));
    f(u)
}

fn record(p: Provider, chars: usize) {
    let today = usage::today_utc();
    let (warn, snapshot) = with(|u| {
        u.record(&today, id(p), chars);
        let limit = APP.get().map_or(0, |a| {
            let s = a.state::<State>();
            let s = s.0.lock().unwrap_or_else(|e| e.into_inner());
            if s.provider == id(p) {
                s.usage_daily_limit
            } else {
                0
            }
        });
        (u.should_warn(&today, id(p), limit), u.clone())
    });
    if let Err(e) = usage::save(&usage::default_path(), &snapshot) {
        log(&format!("usage save failed: {e}"));
    }
    if warn {
        if let Some(app) = APP.get() {
            let _ = app
                .notification()
                .builder()
                .title("Teko")
                .body(format!(
                    "{} is close to the daily limit you set. Teko can switch to another provider when it runs out (Settings > AI).",
                    p.name()
                ))
                .show();
        }
    }
}

/// Today's counts per provider, for Settings > AI.
#[tauri::command]
pub fn usage_today() -> BTreeMap<String, Count> {
    let today = usage::today_utc();
    with(|u| u.today(&today))
}
