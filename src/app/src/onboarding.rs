//! First run: a framed window that walks through language, AI key, microphone and a practice
//! on sample text. The practice calls the AI directly and never reads or pastes into another app.

use crate::bubble::{ai_config, ai_request, Delta, Done, Failed};
use crate::{log, pebble, State};
use tauri::{AppHandle, Emitter, Manager, WebviewUrl, WebviewWindowBuilder};
use teko_ai::{stream_resilient, AiError, CancellationToken};
use teko_core::actions::{self, Action, ActionsConfig, PromptOpts};
use teko_core::diff::word_diff;
use teko_core::settings;

const LABEL: &str = "onboarding";
/// The sample text is a few sentences; refuse anything much larger from the UI.
const MAX_PRACTICE_CHARS: usize = 2000;

pub fn open(app: &AppHandle) {
    if let Some(w) = app.get_webview_window(LABEL) {
        let _ = w.show();
        let _ = w.set_focus();
        return;
    }
    // Same app data dir as every other window: one WebView2 environment (Orbit lesson 6).
    let built = crate::lock::locked(WebviewWindowBuilder::new(
        app,
        LABEL,
        WebviewUrl::App("onboarding.html".into()),
    ))
    .title("Welcome to Teko")
    .inner_size(640.0, 580.0)
    .resizable(false)
    .maximizable(false)
    .center()
    .build();
    if let Err(e) = built {
        log(&format!("onboarding window failed: {e}"));
    }
}

/// Streams `action` on the sample `text` as `practice://delta|done|error` events for `id`.
/// Errors returned here are codes: no_key, empty, generic.
#[tauri::command]
pub fn practice_run(
    app: AppHandle,
    state: tauri::State<State>,
    id: u64,
    action: Action,
    text: String,
) -> Result<(), String> {
    if text.chars().count() > MAX_PRACTICE_CHARS {
        return Err("generic".into());
    }
    let s = state.0.lock().unwrap_or_else(|e| e.into_inner()).clone();
    // The practice teaches the built-in actions, whatever the user later changes.
    let list = actions::resolve(&ActionsConfig::default());
    let prompt = actions::prompt_for(&action, &list, &text, &s.ui_lang, &PromptOpts::default())
        .map_err(|e| match e {
            actions::PromptError::Empty => "empty",
            actions::PromptError::Unknown => "generic",
        })?;
    let cfg = ai_config(&s)?;
    let req = ai_request(prompt.system, prompt.user);
    let lang = s.ui_lang;
    tauri::async_runtime::spawn(async move {
        let token = CancellationToken::new();
        let res = stream_resilient(&cfg, &req, &token, |d| {
            let _ = app.emit_to(LABEL, "practice://delta", Delta { id, text: d });
        })
        .await
        .map(|a| a.text);
        match res {
            Ok(out) => {
                let out = out.trim().to_string();
                let diff = actions::kind_of(&action, &list)
                    .is_edit()
                    .then(|| word_diff(text.trim(), &out));
                let _ = app.emit_to(
                    LABEL,
                    "practice://done",
                    Done {
                        id,
                        text: out,
                        diff,
                        note: None,
                    },
                );
            }
            Err(AiError::Cancelled) => {}
            Err(e) => {
                log(&format!("practice ai error: {e:?}"));
                let message = e.user_message(&lang);
                let _ = app.emit_to(LABEL, "practice://error", Failed { id, message });
            }
        }
    });
    Ok(())
}

/// The last step: remembers that onboarding is done, closes the window and lets Pebble smile.
#[tauri::command]
pub fn finish_onboarding(app: AppHandle, state: tauri::State<State>) -> Result<(), String> {
    let snapshot = {
        let mut s = state.0.lock().unwrap_or_else(|e| e.into_inner());
        s.onboarded = true;
        s.clone()
    };
    if let Err(e) = settings::save(&settings::default_path(), &snapshot) {
        log(&format!("settings save failed: {e}"));
        return Err(teko_core::i18n::t("eng.settings_save"));
    }
    if let Some(w) = app.get_webview_window(LABEL) {
        let _ = w.close();
    }
    let _ = app.run_on_main_thread(|| pebble::mood(teko_pebble::Mood::Happy));
    Ok(())
}

/// Only these targets open; the window never passes a URL of its own.
fn target(kind: &str) -> Option<&'static str> {
    match kind {
        "aistudio" => Some("https://aistudio.google.com/app/apikey"),
        "mic" => Some("ms-settings:privacy-microphone"),
        "speech" => Some("ms-settings:speech"),
        _ => None,
    }
}

#[tauri::command]
pub fn open_target(kind: String) -> Result<(), String> {
    let url = target(&kind).ok_or_else(|| format!("unknown target {kind}"))?;
    // `start` through cmd handles both https: and ms-settings:. The empty "" is the title.
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000; // a GUI app must not flash a console
    std::process::Command::new("cmd")
        .args(["/C", "start", "", url])
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map(|_| ())
        .map_err(|e| {
            log(&format!("open {url} failed: {e}"));
            teko_core::i18n::t("eng.page_failed")
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_listed_targets_open() {
        assert!(target("aistudio").is_some_and(|u| u.starts_with("https://")));
        assert_eq!(target("mic"), Some("ms-settings:privacy-microphone"));
        assert!(target("https://evil.example").is_none());
        assert!(target("").is_none());
    }
}
