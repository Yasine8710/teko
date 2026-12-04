//! Tauri commands called from the UI.

use crate::{log, pebble, shortcut, State};
use serde::Serialize;
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager};
use teko_core::settings::{self, Settings};
use teko_win::keys;

pub const PROVIDERS: [&str; 4] = ["gemini", "anthropic", "openai", "ollama"];

fn known(provider: &str) -> Result<(), String> {
    if PROVIDERS.contains(&provider) {
        Ok(())
    } else {
        Err(format!("unknown provider {provider}"))
    }
}

fn plain(e: keys::KeyError) -> String {
    match e {
        keys::KeyError::Invalid => "That key looks empty or too long.".into(),
        keys::KeyError::Os(m) => {
            log(&format!("credential manager: {m}"));
            "Windows could not save the key.".into()
        }
    }
}

/// Saves the key in Credential Manager. The key never comes back to the UI.
#[tauri::command]
pub fn set_key(provider: String, key: String) -> Result<(), String> {
    known(&provider)?;
    keys::set(keys::SERVICE, &provider, &key).map_err(plain)
}

#[tauri::command]
pub fn has_key(provider: String) -> Result<bool, String> {
    known(&provider)?;
    keys::get(keys::SERVICE, &provider)
        .map(|k| k.is_some())
        .map_err(plain)
}

#[tauri::command]
pub fn delete_key(provider: String) -> Result<(), String> {
    known(&provider)?;
    keys::delete(keys::SERVICE, &provider).map_err(plain)
}

const LANGS: [&str; 5] = ["en", "fr", "ar", "es", "de"];

#[derive(serde::Serialize)]
pub struct BuiltinInfo {
    id: &'static str,
    prompt: &'static str,
}

/// The built-in actions and their default prompts, for Settings > Actions.
#[tauri::command]
pub fn actions_info() -> Vec<BuiltinInfo> {
    teko_core::actions::builtin_prompts()
        .into_iter()
        .map(|(id, prompt)| BuiltinInfo { id, prompt })
        .collect()
}

/// Validate settings before touching global registrations or the saved file.
fn validate(s: &Settings) -> Result<(), String> {
    known(&s.provider)?;
    if !LANGS.contains(&s.ui_lang.as_str()) {
        return Err(format!("unknown language {}", s.ui_lang));
    }
    if s.auto_close_secs > 120 {
        return Err("Auto-close can be at most 120 seconds.".into());
    }
    s.actions.validate()?;
    if !["light", "dark", "system"].contains(&s.theme.as_str()) {
        return Err(format!("unknown theme {}", s.theme));
    }
    if !["default", "formal", "casual", "short"].contains(&s.rewrite_tone.as_str()) {
        return Err(format!("unknown tone {}", s.rewrite_tone));
    }
    if s.translate_target.chars().count() > 40 {
        return Err("That language name is too long.".into());
    }
    if s.mic.chars().count() > 300 {
        return Err("That microphone id is too long.".into());
    }
    if !s.tts_speed.is_finite() || !(0.5..=2.0).contains(&s.tts_speed) {
        return Err("Choose a reading speed between 0.5 and 2.".into());
    }
    if s.tts_voice.chars().count() > 1000 {
        return Err("That voice id is too long.".into());
    }
    if !matches!(s.highlight_mouse.as_str(), "off" | "back" | "forward") {
        return Err("Choose off, back or forward for the mouse button.".into());
    }
    teko_core::shortcut::validate_all(s.shortcuts())?;
    Ok(())
}

/// Fields a window never decides: a stale settings window must not undo `finish_onboarding`.
fn keep_server_fields(old: &Settings, new: Settings) -> Settings {
    Settings {
        onboarded: old.onboarded,
        // Paired from the phone by the Telegram poller, never by the Settings page.
        convo_tg_chat: old.convo_tg_chat,
        ..new
    }
}

fn exe() -> Result<std::path::PathBuf, String> {
    std::env::current_exe().map_err(|e| {
        log(&format!("current_exe failed: {e}"));
        "Teko could not find itself.".to_string()
    })
}

/// Whether Windows starts this Teko at sign-in. Read from the registry each time.
#[tauri::command]
pub fn get_autostart() -> bool {
    exe().is_ok_and(|e| {
        teko_win::autostart::is_enabled(
            teko_win::autostart::RUN_KEY,
            teko_win::autostart::VALUE,
            &e,
        )
    })
}

#[tauri::command]
pub fn set_autostart(on: bool) -> Result<(), String> {
    use teko_win::autostart::{set_enabled, RUN_KEY, VALUE};
    set_enabled(RUN_KEY, VALUE, &exe()?, on).map_err(|e| {
        log(&format!("autostart: {e}"));
        "Windows would not change the startup entry.".to_string()
    })
}

/// Languages matching `query` for the translate-target picker (name, native name or code).
#[tauri::command]
pub fn search_languages(query: String) -> Vec<&'static teko_core::languages::Language> {
    teko_core::languages::search(&query)
}

#[tauri::command]
pub fn get_settings(state: tauri::State<State>) -> Settings {
    state.0.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

/// Validates, re-registers a changed shortcut (the old one stays if the new one is taken),
/// applies Pebble, then writes the file. Returns what is now in force.
#[tauri::command]
pub fn save_settings(
    app: AppHandle,
    state: tauri::State<State>,
    new: Settings,
) -> Result<Settings, String> {
    static SAVE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _save = SAVE.lock().unwrap_or_else(|e| e.into_inner());
    validate(&new)?;
    let old = state.0.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let mut new = keep_server_fields(&old, new);
    new.actions.tidy();
    new.tidy_drop();
    shortcut::rebind_all(&app, &old, &new)?;
    if let Err(e) = settings::save(&settings::default_path(), &new) {
        if let Err(rollback) = shortcut::rebind_all(&app, &new, &old) {
            log(&rollback);
        }
        log(&format!("settings save failed: {e}"));
        return Err("Windows could not save your settings.".into());
    }
    *state.0.lock().unwrap_or_else(|e| e.into_inner()) = new.clone();
    if (old.convo_enabled, &old.convo_apps) != (new.convo_enabled, &new.convo_apps) {
        // Opening a chat app builds a window: never inside this callback.
        let app = app.clone();
        crate::lock::off_callback(move || crate::convo_web::sync(&app));
    }
    shortcut::clear_conflict_notice(&app);
    teko_win::mouse::set_button(teko_win::mouse::Button::parse(&new.highlight_mouse));
    crate::sync_tray(&app, &new);
    crate::crash::set_enabled(new.crash_reports);
    pebble::apply(&new); // never under the lock: apply() may re-enter via the display hook
    crate::drop::apply(&app, &new);
    if old.theme != new.theme {
        apply_theme(&app, &new.theme);
    }
    Ok(new)
}

/// Tells every window the new theme, and sets the native frame to match (None = follow Windows).
fn apply_theme(app: &AppHandle, theme: &str) {
    let _ = app.emit("theme://changed", theme);
    let native = match theme {
        "light" => Some(tauri::Theme::Light),
        "dark" => Some(tauri::Theme::Dark),
        _ => None,
    };
    for w in app.webview_windows().values() {
        let _ = w.set_theme(native);
    }
}

#[derive(Serialize)]
pub struct Check {
    pub ok: bool,
    pub detail: String,
}

pub const CHECKS: [&str; 7] = [
    "capture", "ocr", "mic", "speaker", "search", "provider", "internet",
];

fn run_check(name: &str, provider: &str) -> Check {
    use teko_win::{audio, ocr, screen, search, tts};
    let (ok, detail) = match name {
        "capture" => match screen::capture_rect(0, 0, 16, 16) {
            Ok(_) => (true, "Teko can see the screen.".to_string()),
            Err(e) => (false, format!("Screen capture failed: {e}")),
        },
        "ocr" => match ocr::languages() {
            Ok(l) if !l.is_empty() => (true, format!("Text reading: {}.", l.join(", "))),
            Ok(_) => (false, "No text-reading language is installed.".into()),
            Err(e) => (false, format!("Text reading failed: {e:?}")),
        },
        // Opens the mic and waits for samples; no loudness test (a quiet room is fine).
        "mic" => match audio::Recorder::start(None, |_| {}) {
            Ok(r) => {
                std::thread::sleep(Duration::from_millis(300));
                match r.stop() {
                    Ok(wav) if wav.len() > 1000 => (true, "The microphone works.".into()),
                    Ok(_) => (false, "The microphone gave no sound data.".into()),
                    Err(e) => (false, format!("Microphone failed: {e:?}")),
                }
            }
            Err(e) => (
                false,
                format!(
                    "No microphone, or Windows blocks it (Settings > Privacy > Microphone): {e:?}"
                ),
            ),
        },
        "speaker" => match tts::list_voices() {
            Ok(v) if !v.is_empty() => (true, format!("{} voices installed.", v.len())),
            _ => (false, "No Windows voice is installed.".into()),
        },
        "search" => match search::find_indexed("a", 1, Duration::from_secs(3)) {
            Some(_) => (true, "Windows Search answers.".into()),
            None => (
                false,
                "Windows Search is off. Find still works, but slower.".into(),
            ),
        },
        "provider" => provider_check(provider),
        "internet" => {
            use std::net::{TcpStream, ToSocketAddrs};
            let up = ("github.com", 443)
                .to_socket_addrs()
                .ok()
                .and_then(|mut a| a.next())
                .is_some_and(|a| TcpStream::connect_timeout(&a, Duration::from_secs(4)).is_ok());
            if up {
                (true, "The internet is reachable.".into())
            } else {
                (false, "Teko cannot reach the internet.".into())
            }
        }
        _ => (false, format!("unknown check {name}")),
    };
    Check { ok, detail }
}

fn lang(state: &State) -> String {
    state
        .0
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .ui_lang
        .clone()
}

/// Live-checks a key with the provider. A pasted `key` is saved only when the provider accepts
/// it (or answers "busy", which also means the key was recognised), so a typo never lands in
/// Credential Manager. Without `key` the saved one is tested. Ollama needs no key.
#[tauri::command]
pub async fn validate_key(
    state: tauri::State<'_, State>,
    provider: String,
    key: Option<String>,
) -> Result<(), String> {
    known(&provider)?;
    let lang = lang(&state);
    let p = crate::bubble::provider(&provider).ok_or("unknown provider")?;
    let pasted = key.map(|k| k.trim().to_string()).filter(|k| !k.is_empty());
    let api_key = match (&pasted, provider.as_str()) {
        (_, "ollama") => None,
        (Some(k), _) => Some(k.clone()),
        (None, _) => keys::get(keys::SERVICE, &provider).map_err(plain)?,
    };
    if api_key.is_none() && provider != "ollama" {
        return Err(teko_ai::AiError::BadKey.user_message(&lang));
    }
    let cfg = teko_ai::ProviderConfig::new(p, api_key);
    match teko_ai::validate_key(&cfg).await {
        Ok(()) | Err(teko_ai::AiError::Quota) => {}
        Err(e) => return Err(e.user_message(&lang)),
    }
    if let Some(k) = pasted.filter(|_| provider != "ollama") {
        keys::set(keys::SERVICE, &provider, &k).map_err(plain)?;
    }
    Ok(())
}

#[derive(Serialize)]
pub struct ModelList {
    /// The model used when the setting is empty.
    pub default: String,
    pub models: Vec<String>,
    /// Why the list could not be read; the window then offers a free-text field.
    pub error: Option<String>,
}

/// The provider's own model list, read with the saved key. Never fails the window: on trouble
/// the default model comes back with `error` set.
#[tauri::command]
pub async fn provider_models(
    state: tauri::State<'_, State>,
    provider: String,
) -> Result<ModelList, String> {
    known(&provider)?;
    let lang = lang(&state);
    let p = crate::bubble::provider(&provider).ok_or("unknown provider")?;
    let default = p.default_model().to_string();
    let listed = match keys::get(keys::SERVICE, &provider) {
        Err(e) => Err(plain(e)),
        Ok(None) if provider != "ollama" => Err(teko_ai::AiError::BadKey.user_message(&lang)),
        Ok(key) => teko_ai::list_models(&teko_ai::ProviderConfig::new(p, key))
            .await
            .map_err(|e| e.user_message(&lang)),
    };
    Ok(match listed {
        Ok(models) => ModelList {
            default,
            models,
            error: None,
        },
        Err(error) => ModelList {
            default,
            models: vec![],
            error: Some(error),
        },
    })
}

fn provider_check(provider: &str) -> (bool, String) {
    let Some(p) = crate::bubble::provider(provider) else {
        return (false, format!("unknown provider {provider}"));
    };
    let key = match keys::get(keys::SERVICE, provider) {
        Ok(k) => k,
        Err(e) => return (false, plain(e)),
    };
    if key.is_none() && provider != "ollama" {
        return (false, "No AI key yet. Add one in the AI tab.".into());
    }
    let cfg = teko_ai::ProviderConfig::new(p, key);
    match tauri::async_runtime::block_on(teko_ai::validate_key(&cfg)) {
        Ok(()) => (true, "The AI answered.".into()),
        Err(e) => (false, e.user_message("en")),
    }
}

/// One self-test of "Check my PC". The window runs them one at a time: parallel clipboard and
/// foreground calls were flaky. A hung Windows call is abandoned after 20 s.
#[tauri::command]
pub async fn check_pc(state: tauri::State<'_, State>, name: String) -> Result<Check, String> {
    if !CHECKS.contains(&name.as_str()) {
        return Err(format!("unknown check {name}"));
    }
    let provider = state
        .0
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .provider
        .clone();
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(run_check(&name, &provider));
    });
    tauri::async_runtime::spawn_blocking(move || {
        rx.recv_timeout(Duration::from_secs(20)).unwrap_or(Check {
            ok: false,
            detail: "This test did not answer in time.".into(),
        })
    })
    .await
    .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn speech_settings_reject_invalid_rates_and_long_ids() {
        for speed in [f64::NAN, f64::INFINITY, 0.49, 2.01] {
            assert!(validate(&Settings {
                tts_speed: speed,
                ..Default::default()
            })
            .is_err());
        }
        for speed in [0.5, 1.0, 2.0] {
            assert!(validate(&Settings {
                tts_speed: speed,
                ..Default::default()
            })
            .is_ok());
        }
        assert!(validate(&Settings {
            tts_voice: "x".repeat(1001),
            ..Default::default()
        })
        .is_err());
    }

    #[test]
    fn validate_refuses_unknown_provider_language_and_empty_shortcut() {
        assert!(validate(&Settings::default()).is_ok());
        let bad = |f: fn(&mut Settings)| {
            let mut s = Settings::default();
            f(&mut s);
            validate(&s).is_err()
        };
        assert!(bad(|s| s.provider = "evil".into()));
        assert!(bad(|s| s.ui_lang = "xx".into()));
        assert!(bad(|s| s.shortcut = "  ".into()));
        assert!(bad(|s| s.auto_close_secs = 121));
        assert!(!bad(|s| s.auto_close_secs = 120));
    }

    #[test]
    fn a_stale_window_cannot_reset_onboarded() {
        let old = Settings {
            onboarded: true,
            ..Settings::default()
        };
        let stale = Settings {
            onboarded: false,
            dock: teko_core::settings::Corner::TopLeft,
            ..Settings::default()
        };
        let merged = keep_server_fields(&old, stale);
        assert!(merged.onboarded);
        assert_eq!(merged.dock, teko_core::settings::Corner::TopLeft);
    }

    #[test]
    fn unknown_check_name_is_not_run() {
        assert!(!run_check("nope", "gemini").ok);
    }

    #[test]
    fn unknown_provider_is_refused_before_credential_manager() {
        assert!(set_key("evil/../x".into(), "k".into()).is_err());
        assert!(has_key("".into()).is_err());
        assert!(delete_key("Gemini".into()).is_err());
    }
}
