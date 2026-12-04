//! Meeting notes (#121): the person starts it (voice "take notes of this meeting", after a yes);
//! Teko records one-minute pieces of the microphone and of what the PC plays (the call), writes
//! each down while the next records, and on Stop turns the transcript into notes saved as a chat.
//! A pill with a red dot and the time stays on screen the whole time; Stop is on it.

use crate::{log, State};
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::{mpsc, Mutex};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindowBuilder};
use teko_core::meeting::{self, Piece};
use teko_win::audio::{wav_peak, AudioError, Recorder};

const LABEL: &str = "meeting";
/// One piece, under the recorder's 60 s cap so no words are cut by it.
const PIECE: Duration = Duration::from_secs(59);

static ON: AtomicBool = AtomicBool::new(false);
static STOP: AtomicBool = AtomicBool::new(false);
static SINCE: Mutex<Option<Instant>> = Mutex::new(None);

fn settings(app: &AppHandle) -> teko_core::settings::Settings {
    app.state::<State>()
        .0
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
}

/// Voice command `meeting` with start.
pub fn start(app: &AppHandle) -> Result<String, String> {
    if ON.swap(true, SeqCst) {
        return Ok("Teko is already taking notes.".into());
    }
    STOP.store(false, SeqCst);
    let s = settings(app);
    let mic = (!s.mic.is_empty()).then(|| s.mic.clone());
    // Both sources are opened once here, so a missing microphone or speakers is said now.
    let first = open(mic.clone());
    if first.0.is_none() && first.1.is_none() {
        ON.store(false, SeqCst);
        return Err("Teko can't hear the microphone or the speakers.".into());
    }
    *SINCE.lock().unwrap_or_else(|e| e.into_inner()) = Some(Instant::now());
    log("meeting: notes started");
    show_pill(app);
    let (tx, rx) = mpsc::channel::<(u32, Option<Vec<u8>>, Option<Vec<u8>>)>();
    let writer = {
        let app = app.clone();
        std::thread::spawn(move || {
            rx.into_iter()
                .map(|(minute, mic, spk)| Piece {
                    minute,
                    you: hear(&app, mic),
                    others: hear(&app, spk),
                })
                .collect::<Vec<_>>()
        })
    };
    let app = app.clone();
    std::thread::spawn(move || {
        let mut rec = first;
        let mut minute = 0;
        loop {
            let began = Instant::now();
            while began.elapsed() < PIECE && !STOP.load(SeqCst) {
                std::thread::sleep(Duration::from_millis(100));
            }
            let stop = |r: Option<Recorder>| r.and_then(|r| r.stop().ok());
            let _ = tx.send((minute, stop(rec.0), stop(rec.1)));
            minute += 1;
            if STOP.load(SeqCst) || minute >= meeting::MAX_MINUTES {
                break;
            }
            rec = open(mic.clone());
        }
        drop(tx);
        hide_pill(&app);
        let pieces = writer.join().unwrap_or_default();
        finish(&app, &pieces);
        *SINCE.lock().unwrap_or_else(|e| e.into_inner()) = None;
        ON.store(false, SeqCst);
    });
    Ok("Teko is taking notes. Say \"stop the notes\" or press Stop on the red pill.".into())
}

/// Voice command `meeting` with stop, and the pill's Stop.
pub fn stop() -> Result<String, String> {
    if !ON.load(SeqCst) {
        return Ok("Teko isn't taking notes.".into());
    }
    STOP.store(true, SeqCst);
    Ok("Stopping. Your notes will be in Chat in a moment.".into())
}

/// The microphone (the chosen one, else the default) and the speakers.
fn open(mic: Option<String>) -> (Option<Recorder>, Option<Recorder>) {
    let m = Recorder::start(mic.clone(), |_| {})
        .or_else(|e| match (&mic, e) {
            (Some(_), AudioError::NoMicrophone) => Recorder::start(None, |_| {}),
            (_, e) => Err(e),
        })
        .map_err(|e| log(&format!("meeting: microphone: {e:?}")))
        .ok();
    let s = Recorder::start_speakers(|_| {})
        .map_err(|e| log(&format!("meeting: speakers: {e:?}")))
        .ok();
    (m, s)
}

/// One side of one piece, written down; a quiet one is skipped.
fn hear(app: &AppHandle, wav: Option<Vec<u8>>) -> String {
    let Some(wav) = wav.filter(|w| wav_peak(w) >= meeting::QUIET_PEAK) else {
        return String::new();
    };
    tauri::async_runtime::block_on(crate::voice::transcribe_with(app, &wav, meeting::HEAR))
        .map_err(|e| log(&format!("meeting: a piece was not written down: {e}")))
        .unwrap_or_default()
}

fn finish(app: &AppHandle, pieces: &[Piece]) {
    let transcript = meeting::transcript(pieces);
    if transcript.trim().is_empty() {
        return notify(app, "Teko heard nobody speak, so there are no notes.");
    }
    let s = settings(app);
    let notes = crate::bubble::ai_config(&s)
        .ok()
        .and_then(|cfg| {
            let req = crate::bubble::ai_request(meeting::NOTES.into(), transcript.clone());
            let token = teko_ai::CancellationToken::new();
            tauri::async_runtime::block_on(teko_ai::stream_resilient(&cfg, &req, &token, |_| {}))
                .map_err(|e| log(&format!("meeting: notes ai error: {e:?}")))
                .ok()
        })
        .map(|a| a.text.trim().to_string())
        .filter(|t| !t.is_empty())
        .unwrap_or_else(|| format!("# Meeting notes\n\nTeko couldn't write the summary, here is what was said.\n\n{transcript}"));
    let user = format!("Meeting transcript:\n\n{transcript}");
    match app.state::<crate::chat::ChatState>().create_titled(
        &s,
        &meeting::title(&notes),
        &user,
        &notes,
    ) {
        Ok(_) => {
            log(&format!("meeting: notes saved ({} minutes)", pieces.len()));
            notify(app, "Your meeting notes are in Chat (Alt+Q).");
        }
        Err(e) => notify(app, &e),
    }
    let (app, short) = (app.clone(), meeting::short(&notes));
    tauri::async_runtime::spawn(async move {
        let _ = crate::telegram::notify(&app, &short, &[]).await;
    });
}

fn notify(app: &AppHandle, body: &str) {
    use tauri_plugin_notification::NotificationExt;
    crate::sfx::play(app, teko_core::sfx::Sfx::AllDone);
    let _ = app.notification().builder().title("Teko").body(body).show();
}

// ---------------------------------------------------------------- the pill

fn show_pill(app: &AppHandle) {
    status_pill(app, LABEL, "meeting.html", "Teko is taking notes");
}

/// A small pill at the top centre, over every window and never focused: the meeting's red one,
/// or focus time's (`focus.html`, #127).
pub fn status_pill(app: &AppHandle, label: &'static str, page: &'static str, title: &'static str) {
    let app2 = app.clone();
    crate::lock::off_callback(move || {
        let w = match app2.get_webview_window(label) {
            Some(w) => w,
            None => match crate::lock::locked(WebviewWindowBuilder::new(
                &app2,
                label,
                WebviewUrl::App(page.into()),
            ))
            .title(title)
            .transparent(true)
            .decorations(false)
            .always_on_top(true)
            .skip_taskbar(true)
            .shadow(false)
            .resizable(false)
            .focusable(false)
            .inner_size(260.0, 48.0)
            .build()
            {
                Ok(w) => w,
                Err(e) => return log(&format!("{label}: pill failed: {e}")),
            },
        };
        if let Some(m) = w.current_monitor().ok().flatten() {
            let (ms, sc) = (m.size(), m.scale_factor());
            let x = ms.width as f64 / sc / 2.0 - 130.0;
            let _ = w.set_position(tauri::LogicalPosition::new(x, 12.0));
        }
        let _ = w.show();
    });
}

fn hide_pill(app: &AppHandle) {
    close_pill(app, LABEL);
}

pub fn close_pill(app: &AppHandle, label: &str) {
    if let Some(w) = app.get_webview_window(label) {
        let _ = w.close();
    }
}

/// Seconds since the notes started, for the pill's clock; None when not recording.
#[tauri::command]
pub fn meeting_elapsed() -> Option<u64> {
    SINCE
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .map(|t| t.elapsed().as_secs())
}

#[tauri::command]
pub fn meeting_stop() {
    let _ = stop();
}
