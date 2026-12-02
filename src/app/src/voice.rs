//! Hold-to-talk: the shortcut held starts the microphone, releasing it sends the recording to
//! Gemini, which writes down what was said; the bubble then answers that text as a question.
//! Only Gemini can listen today, so other providers get a plain message instead.

use crate::bubble::{self, Open};
use crate::chat::base64;
use crate::{log, pebble, State};
use serde::Serialize;
use std::sync::Mutex;
use tauri::{AppHandle, Emitter, Manager};
use teko_ai::{stream_resilient, AiError, CancellationToken, ChatRequest, Message, Part, Role};
use teko_pebble::Mood;
use teko_win::audio::{self, AudioError, Recorder};

/// Shorter than this is a fumbled hold, not a question: 0.4 s of 16 kHz 16-bit mono.
const MIN_WAV_BYTES: usize = 44 + 16_000 * 2 * 2 / 5;
const SYSTEM: &str = "You transcribe speech. Write down exactly what the speaker says, in the \
language they speak, with normal punctuation. Output only the transcript. If there is no \
intelligible speech, output exactly: [no speech]";

enum Active {
    Recording(Recorder),
    /// Voice cannot start (no key, wrong provider): the bubble says why on release.
    Blocked(&'static str),
}

static ACTIVE: Mutex<Option<Active>> = Mutex::new(None);
/// What was selected when the hold began (read by UI Automation, no keys sent).
static HELD: Mutex<Option<String>> = Mutex::new(None);
static NEXT_ID: Mutex<u64> = Mutex::new(0);

fn active() -> std::sync::MutexGuard<'static, Option<Active>> {
    ACTIVE.lock().unwrap_or_else(|e| e.into_inner())
}

fn next_id() -> u64 {
    let mut g = NEXT_ID.lock().unwrap_or_else(|e| e.into_inner());
    *g += 1;
    *g
}

#[derive(Clone, Serialize)]
struct VoiceText {
    id: u64,
    text: String,
    /// A built-in action named by the spoken verb, when the request pointed at a selection.
    action: Option<&'static str>,
}

#[derive(Clone, Serialize)]
struct VoiceFailed {
    id: u64,
    message: String,
}

/// The transcript, or None when the model heard nothing. Strips wrapping quotes and the marker.
pub(crate) fn clean_transcript(raw: &str) -> Option<String> {
    let t = raw
        .trim()
        .trim_matches(|c| matches!(c, '"' | '“' | '”'))
        .trim();
    if t.is_empty() || t.eq_ignore_ascii_case("[no speech]") {
        None
    } else {
        Some(t.to_string())
    }
}

pub(crate) fn too_short(wav_len: usize) -> bool {
    wav_len < MIN_WAV_BYTES
}

/// Notice code for a microphone problem (the bubble shows `err.<code>`).
pub(crate) fn mic_notice(e: &AudioError) -> &'static str {
    match e {
        AudioError::NoMicrophone => "no_mic",
        AudioError::Blocked => "mic_blocked",
        AudioError::Muted => "mic_muted",
        AudioError::Other(_) => "mic_failed",
    }
}

/// The microphone level as waves beside Pebble: at most about 3 a second, and only for real sound.
pub(crate) fn meter(app: &AppHandle) -> impl FnMut(f32) + Send + 'static {
    let app = app.clone();
    let mut last = std::time::Instant::now() - std::time::Duration::from_secs(1);
    move |level| {
        if level > 0.06 && last.elapsed() > std::time::Duration::from_millis(330) {
            last = std::time::Instant::now();
            let _ = app.run_on_main_thread(pebble::pulse);
        }
    }
}

/// Hold started: open the microphone. A chosen microphone that is gone falls back to the default.
pub fn hold_start(app: &AppHandle) {
    if active().is_some() {
        return;
    }
    let s = app
        .state::<State>()
        .0
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone();
    let blocked = if s.provider != "gemini" {
        Some("voice_provider")
    } else if bubble::needs_key(&s.provider) {
        Some("no_key")
    } else {
        None
    };
    if let Some(code) = blocked {
        *active() = Some(Active::Blocked(code));
        return;
    }
    let device = (!s.mic.is_empty()).then(|| s.mic.clone());
    let started = Recorder::start(device.clone(), meter(app)).or_else(|e| match (&device, &e) {
        (Some(_), AudioError::NoMicrophone) => Recorder::start(None, meter(app)),
        _ => Err(e),
    });
    match started {
        Ok(r) => {
            *active() = Some(Active::Recording(r));
            *HELD.lock().unwrap_or_else(|e| e.into_inner()) = None;
            std::thread::spawn(|| {
                let seen = teko_win::peek_selection();
                *HELD.lock().unwrap_or_else(|e| e.into_inner()) = seen;
            });
            crate::sfx::play(app, teko_core::sfx::Sfx::RecOn);
            pebble::summon(Mood::Listening);
            pebble::react(app, teko_core::life::TekoEvent::Listening);
        }
        Err(e) => {
            log(&format!("microphone failed: {e}"));
            *active() = Some(Active::Blocked(mic_notice(&e)));
        }
    }
}

/// A hold let go too soon to say anything: drop the recording quietly (the menu opens instead).
pub fn hold_cancel() {
    // Dropping the Recorder stops the microphone; the tap that follows moves Kumo on.
    active().take();
    HELD.lock().unwrap_or_else(|e| e.into_inner()).take();
}

/// Hold released: stop, then transcribe in the background and let the bubble answer.
pub fn hold_end(app: &AppHandle, show_pebble: bool) {
    let Some(state) = active().take() else {
        return pebble::rest(show_pebble);
    };
    match state {
        Active::Blocked(code) => {
            pebble::rest(show_pebble);
            open_bubble(app, 0, Some(code));
        }
        Active::Recording(rec) => {
            crate::sfx::play(app, teko_core::sfx::Sfx::RecOff);
            let id = next_id();
            open_bubble(app, id, None);
            let app = app.clone();
            tauri::async_runtime::spawn(async move {
                let wav = tauri::async_runtime::spawn_blocking(move || rec.stop()).await;
                let res = match wav {
                    Ok(Ok(w)) if too_short(w.len()) => Err("too_short".to_string()),
                    Ok(Ok(w)) => transcribe(&app, &w).await,
                    Ok(Err(e)) => {
                        log(&format!("recording failed: {e}"));
                        Err(e.to_string())
                    }
                    Err(e) => Err(e.to_string()),
                };
                match res {
                    Ok(text) => {
                        // "Make this shorter": the selection read when the hold began goes into the
                        // bubble and the verb picks the action.
                        let reference = teko_core::spoken::about_selection(&text);
                        let held = HELD.lock().unwrap_or_else(|e| e.into_inner()).take();
                        let selection = reference.and(held).filter(|t| !t.trim().is_empty());
                        // No selection to act on: a question about the screen opens the area picker.
                        let screen = selection.is_none() && teko_core::spoken::about_screen(&text);
                        let mut action = None;
                        if let Some(sel) = selection {
                            if let Some(open) = bubble::attach_selection(&app, id, sel) {
                                let _ = app.emit_to("bubble", "bubble://open", open);
                                action = reference.and_then(|r| r.action);
                            }
                        }
                        if screen {
                            action = Some("screentext");
                        }
                        let _ =
                            app.emit_to("bubble", "voice://text", VoiceText { id, text, action });
                    }
                    Err(message) => {
                        let _ = app.emit_to("bubble", "voice://error", VoiceFailed { id, message });
                        pebble::cue(&app, teko_pebble::activity::Cue::Fail);
                    }
                }
            });
        }
    }
}

/// Longest the instruction after a highlight is listened for, and how long to wait for the first
/// word. Quiet this long after speech means the sentence is finished.
const INSTRUCTION_MAX_MS: u64 = 12_000;
const INSTRUCTION_START_MS: u64 = 6_000;
const INSTRUCTION_QUIET_MS: u64 = 1_200;

static LISTENING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Whether the instruction is complete: the person spoke and then went quiet, or time ran out.
pub(crate) fn instruction_over(elapsed_ms: u64, last_loud_ms: Option<u64>) -> bool {
    match last_loud_ms {
        Some(last) => {
            elapsed_ms.saturating_sub(last) >= INSTRUCTION_QUIET_MS
                || elapsed_ms >= INSTRUCTION_MAX_MS
        }
        None => elapsed_ms >= INSTRUCTION_START_MS,
    }
}

/// Highlight and ask: the marked area is open in the bubble, so listen for what to do with it.
/// Nothing to press: it stops when the person goes quiet. Without Gemini or a microphone it does
/// nothing and the bubble's own menu is the way on.
pub fn listen_for_instruction(app: &AppHandle) {
    use std::sync::atomic::Ordering;
    let s = app
        .state::<State>()
        .0
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone();
    if s.provider != "gemini" || bubble::needs_key(&s.provider) || active().is_some() {
        return;
    }
    if LISTENING.swap(true, Ordering::SeqCst) {
        return;
    }
    let t0 = std::time::Instant::now();
    // 0 means nothing loud yet; otherwise milliseconds since the start of the last loud sound.
    let loud = std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0));
    let mut pulse = meter(app);
    let heard = loud.clone();
    let device = (!s.mic.is_empty()).then(|| s.mic.clone());
    let started = Recorder::start(device.clone(), move |level| {
        if level > 0.06 {
            heard.store(t0.elapsed().as_millis() as u64 + 1, Ordering::Relaxed);
        }
        pulse(level);
    });
    let rec = match started {
        Ok(r) => r,
        Err(e) => {
            log(&format!("instruction microphone failed: {e}"));
            LISTENING.store(false, Ordering::SeqCst);
            return;
        }
    };
    crate::sfx::play(app, teko_core::sfx::Sfx::RecOn);
    pebble::react(app, teko_core::life::TekoEvent::Listening);
    let _ = app.emit_to("bubble", "highlight://listening", ());
    let app = app.clone();
    std::thread::spawn(move || {
        loop {
            std::thread::sleep(std::time::Duration::from_millis(100));
            let last = loud.load(Ordering::Relaxed);
            if instruction_over(
                t0.elapsed().as_millis() as u64,
                (last != 0).then(|| last - 1),
            ) {
                break;
            }
        }
        let spoke = loud.load(Ordering::Relaxed) != 0;
        crate::sfx::play(&app, teko_core::sfx::Sfx::RecOff);
        let wav = rec.stop();
        tauri::async_runtime::spawn(async move {
            let text = match wav {
                Ok(w) if spoke && !too_short(w.len()) => transcribe(&app, &w).await.ok(),
                _ => None,
            };
            LISTENING.store(false, Ordering::SeqCst);
            let _ = app.emit_to("bubble", "highlight://spoken", text);
        });
    });
}

fn open_bubble(app: &AppHandle, voice: u64, notice: Option<&'static str>) {
    let s = app
        .state::<State>()
        .0
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone();
    let anchor = pebble::summon(if voice != 0 {
        Mood::Thinking
    } else {
        Mood::Oops
    });
    let open = Open::ask(&s, notice, (voice != 0).then_some(voice));
    bubble::show(app, open, 0, bubble::anchor_or_cursor(anchor));
}

/// Plain-words error for the bubble.
pub(crate) async fn transcribe(app: &AppHandle, wav: &[u8]) -> Result<String, String> {
    transcribe_with(app, wav, SYSTEM).await
}

/// The same, with a prompt of its own (dictation asks for clean written text).
pub(crate) async fn transcribe_with(
    app: &AppHandle,
    wav: &[u8],
    system: &str,
) -> Result<String, String> {
    let s = app
        .state::<State>()
        .0
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone();
    let lang = s.ui_lang.clone();
    if s.voice_input == "local" {
        return local_words(wav, &lang).await;
    }
    let cfg = bubble::ai_config(&s).map_err(|c| {
        if c == "no_key" {
            AiError::BadKey.user_message(&lang)
        } else {
            AiError::Other("settings".into()).user_message(&lang)
        }
    })?;
    let req = ChatRequest {
        system: Some(system.into()),
        messages: vec![Message {
            role: Role::User,
            content: vec![Part::Audio {
                mime: "audio/wav".into(),
                data_b64: base64(wav),
            }],
        }],
    };
    let token = CancellationToken::new();
    let out = match stream_resilient(&cfg, &req, &token, |_| {}).await {
        Ok(a) => a.text,
        // Busy or out of quota: the engine on this PC steps in when it is installed (#77).
        Err(AiError::Busy | AiError::Quota) if crate::local_voice::ready() => {
            return local_words(wav, &lang).await;
        }
        Err(e) => {
            log(&format!("transcription failed: {e:?}"));
            return Err(e.user_message(&lang));
        }
    };
    clean_transcript(&out).ok_or_else(|| "no_speech".to_string())
}

/// The words from the engine on this PC, or a plain reason.
pub(crate) async fn local_words(wav: &[u8], lang: &str) -> Result<String, String> {
    let (wav, l) = (wav.to_vec(), lang.to_string());
    let out =
        tauri::async_runtime::spawn_blocking(move || crate::local_voice::transcribe(&wav, &l))
            .await
            .map_err(|e| e.to_string())?;
    match out {
        Ok(t) => clean_transcript(&t).ok_or_else(|| "no_speech".to_string()),
        Err(e) => {
            log(&format!("local transcription failed: {e}"));
            Err(if e == "not_installed" {
                teko_core::local_voice::missing(lang).into()
            } else {
                AiError::Other("local voice".into()).user_message(lang)
            })
        }
    }
}

#[derive(Serialize)]
pub struct Mic {
    id: String,
    name: String,
    is_default: bool,
}

/// The microphones Windows lists, for the Voice tab.
#[tauri::command]
pub async fn list_mics() -> Result<Vec<Mic>, String> {
    tauri::async_runtime::spawn_blocking(audio::list_input_devices)
        .await
        .map_err(|e| e.to_string())?
        .map(|v| {
            v.into_iter()
                .map(|d| Mic {
                    id: d.id,
                    name: d.name,
                    is_default: d.is_default,
                })
                .collect()
        })
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transcript_is_cleaned_and_silence_is_none() {
        assert_eq!(
            clean_transcript("  Hello there. \n"),
            Some("Hello there.".into())
        );
        assert_eq!(clean_transcript("\"Bonjour\""), Some("Bonjour".into()));
        assert_eq!(clean_transcript("[no speech]"), None);
        assert_eq!(clean_transcript(" [No Speech] "), None);
        assert_eq!(clean_transcript("   "), None);
    }

    #[test]
    fn a_fumbled_hold_is_too_short() {
        assert!(too_short(44));
        assert!(too_short(MIN_WAV_BYTES - 1));
        assert!(!too_short(MIN_WAV_BYTES));
        assert!(!too_short(1_920_044));
    }

    #[test]
    fn the_instruction_ends_when_the_person_goes_quiet() {
        assert!(
            !instruction_over(3_000, None),
            "still waiting for a first word"
        );
        assert!(instruction_over(INSTRUCTION_START_MS, None));
        assert!(!instruction_over(2_000, Some(1_500)), "still talking");
        assert!(instruction_over(3_000, Some(1_700)), "quiet for 1.3 s");
        assert!(
            instruction_over(INSTRUCTION_MAX_MS, Some(INSTRUCTION_MAX_MS)),
            "never longer than the cap"
        );
    }

    #[test]
    fn microphone_errors_map_to_notices() {
        assert_eq!(mic_notice(&AudioError::NoMicrophone), "no_mic");
        assert_eq!(mic_notice(&AudioError::Blocked), "mic_blocked");
        assert_eq!(mic_notice(&AudioError::Muted), "mic_muted");
        assert_eq!(mic_notice(&AudioError::Other("x".into())), "mic_failed");
    }
}
