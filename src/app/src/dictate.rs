//! Dictation: hold the shortcut, speak, let go, and the words are typed into the app that has the
//! cursor. It never types into a password field, and the clipboard is put back after the paste.
//! Only Gemini can listen today (the same recording and transcription as hold-to-talk).

use crate::{bubble, log, pebble, read_aloud, voice, State};
use std::sync::Mutex;
use tauri::{AppHandle, Manager};
use tauri_plugin_notification::NotificationExt;
use teko_core::settings::Settings;
use teko_core::sfx::Sfx;
use teko_pebble::activity::Cue;
use teko_win::audio::{AudioError, Recorder};

const SYSTEM: &str =
    "You are a dictation engine. Write down what the speaker says, in the language \
they speak, as clean written text: add punctuation and capital letters, remove filler sounds \
(um, uh, euh, äh, eh) and false starts, keep every real word and the speaker's meaning. Do not \
answer, translate, explain or add anything. Output only the text. If there is no intelligible \
speech, output exactly: [no speech]";

enum Held {
    Recording {
        rec: Recorder,
        hwnd: isize,
    },
    /// Refused at the press (switched off, no key, password field): the release does nothing.
    Refused,
}

static HELD: Mutex<Option<Held>> = Mutex::new(None);

fn held() -> std::sync::MutexGuard<'static, Option<Held>> {
    HELD.lock().unwrap_or_else(|e| e.into_inner())
}

fn settings(app: &AppHandle) -> Settings {
    app.state::<State>()
        .0
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
}

/// Why dictation must not start, as the bubble's notice code: switched off, wrong provider, no key,
/// or the cursor is in a password field.
pub(crate) fn refusal(s: &Settings, no_key: bool, password: bool) -> Option<&'static str> {
    if !s.dictate_enabled {
        Some("dictate_off")
    } else if s.provider != "gemini" {
        Some("voice_provider")
    } else if no_key {
        Some("no_key")
    } else if password {
        Some("password")
    } else {
        None
    }
}

/// The shortcut went down: check, then open the microphone.
pub fn press(app: &AppHandle) {
    if held().is_some() {
        return;
    }
    let s = settings(app);
    // A UIA failure means "cannot tell": typing goes on. Only a positive answer refuses.
    let password = teko_win::uia::focused_is_password().unwrap_or(false);
    if let Some(code) = refusal(&s, bubble::needs_key(&s.provider), password) {
        *held() = Some(Held::Refused);
        return read_aloud::notice(app, code);
    }
    let hwnd = teko_win::foreground::get();
    let device = (!s.mic.is_empty()).then(|| s.mic.clone());
    let started =
        Recorder::start(device.clone(), voice::meter(app)).or_else(|e| match (&device, &e) {
            (Some(_), AudioError::NoMicrophone) => Recorder::start(None, voice::meter(app)),
            _ => Err(e),
        });
    match started {
        Ok(rec) => {
            *held() = Some(Held::Recording { rec, hwnd });
            crate::sfx::play(app, Sfx::RecOn);
            pebble::cue(app, Cue::HoldStart);
        }
        Err(e) => {
            log(&format!("dictation microphone failed: {e}"));
            *held() = Some(Held::Refused);
            read_aloud::notice(app, voice::mic_notice(&e));
        }
    }
}

/// The shortcut was let go: transcribe, clean up, type.
pub fn release(app: &AppHandle) {
    let Some(Held::Recording { rec, hwnd }) = held().take() else {
        return;
    };
    crate::sfx::play(app, Sfx::RecOff);
    pebble::cue(app, Cue::Ask);
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let wav = tauri::async_runtime::spawn_blocking(move || rec.stop()).await;
        let wav = match wav {
            Ok(Ok(w)) if !voice::too_short(w.len()) => w,
            Ok(Ok(_)) => return rested(&app), // a fumbled tap: nothing to type
            other => {
                log(&format!("dictation recording failed: {other:?}"));
                return failed(&app, Some("mic_failed"));
            }
        };
        let text = match voice::transcribe_with(&app, &wav, SYSTEM).await {
            Ok(t) => teko_core::dictation::clean(&t),
            Err(m) if m == "no_speech" => return failed(&app, Some("no_speech")),
            Err(m) => {
                let _ = app.notification().builder().title("Teko").body(&m).show();
                return failed(&app, None);
            }
        };
        if text.is_empty() {
            return failed(&app, Some("no_speech"));
        }
        // The cursor may have moved into a password field while the words were written down.
        if teko_win::uia::focused_is_password().unwrap_or(false) {
            return failed(&app, Some("password"));
        }
        let typed =
            tauri::async_runtime::spawn_blocking(move || teko_win::paste_text(hwnd, &text)).await;
        match typed {
            Ok(Ok(())) => pebble::cue(&app, Cue::Answer),
            Ok(Err(e)) => {
                log(&format!("dictation paste failed: {e:?}"));
                let code = match e {
                    teko_win::PasteError::Elevated => "elevated",
                    _ => "generic",
                };
                failed(&app, Some(code))
            }
            Err(e) => {
                log(&format!("dictation paste task failed: {e}"));
                failed(&app, Some("generic"))
            }
        }
    });
}

fn rested(app: &AppHandle) {
    pebble::cue(app, Cue::Answer);
}

fn failed(app: &AppHandle, code: Option<&'static str>) {
    pebble::cue(app, Cue::Fail);
    crate::sfx::play(app, Sfx::Oops);
    if let Some(code) = code {
        read_aloud::notice(app, code);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refusals_in_order() {
        let mut s = Settings::default();
        assert_eq!(refusal(&s, false, false), None);
        assert_eq!(
            refusal(&s, false, true),
            Some("password"),
            "never into a password field"
        );
        assert_eq!(
            refusal(&s, true, true),
            Some("no_key"),
            "a missing key is said first"
        );
        s.provider = "openai".into();
        assert_eq!(refusal(&s, false, false), Some("voice_provider"));
        s.dictate_enabled = false;
        assert_eq!(
            refusal(&s, true, true),
            Some("dictate_off"),
            "switched off wins over everything"
        );
    }
}
