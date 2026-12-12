//! Dictation: press the shortcut and speak; the words are typed into the app that has the cursor
//! while you talk. Hold the keys and let go to stop, or tap them once: Teko then listens until
//! you tap again, press Esc or stay quiet for 3 seconds.
//!
//! About every second the newest audio is written down (Gemini): only what came after the sealed
//! words, plus a short overlap (`teko_core::along::Window`), so live words keep coming however long
//! the dictation runs. A word is typed once two of those transcripts agree on it and it is not
//! among the newest (`teko_core::along::Live`); the rest waits on the card beside Kumo. When you stop, the whole recording is written down once
//! more and the typed words are corrected in place when that is safe. Nothing is ever typed into
//! a password field or into another window than the one you started in, nothing is typed while
//! Ctrl, Alt, Shift or Win is held, and nothing is erased after you clicked or typed yourself.

use crate::{along, bubble, log, pebble, read_aloud, voice, State};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Manager};
use tauri_plugin_notification::NotificationExt;
use teko_core::along::{Fix, Live, Window};
use teko_core::endpoint::{Endpoint, Event as Heard};
use teko_core::settings::Settings;
use teko_core::sfx::Sfx;
use teko_pebble::activity::Cue;
use teko_win::audio::{AudioError, Recorder, SAMPLE_RATE};
use teko_win::{control, foreground, input};

/// The last check, on the whole recording.
const SYSTEM: &str =
    "You are a dictation engine. Write down what the speaker says, in the language \
they speak, as clean written text: add punctuation and capital letters, remove filler sounds \
(um, uh, euh, äh, eh) and false starts, keep every real word and the speaker's meaning. When the \
speaker corrects themselves (\"Monday, no, Tuesday\", \"scratch that\", \"I mean\"), keep only the \
corrected version. Leave out other voices (a TV, radio or people in the background), coughs and \
noises. Do not answer, translate, explain or add anything. Output only the text. If there is no \
intelligible speech, output exactly: [no speech]";

/// The live transcripts, on a recording that is still going on.
const LIVE: &str = "You are a live dictation engine. The recording is still going on. Write down \
what the main speaker has said so far, in the language they speak, as clean written text: \
punctuation and capital letters, no filler sounds (um, uh, euh, äh, eh), no false starts. When the \
speaker corrects themselves (\"Monday, no, Tuesday\", \"scratch that\", \"I mean\"), keep only the \
corrected version. Leave out other voices (a TV, radio or people in the background), coughs and \
noises. The recording may stop in the middle of a word: leave that word out. Output only the \
text. If there is no intelligible speech yet, output exactly: [no speech]";

/// Held at least this long, letting go stops; a shorter tap keeps Teko listening.
const HOLD: Duration = Duration::from_millis(600);
/// A live transcript of the newest audio, this often, at most this many at once: about one
/// request a second. Free keys have per-minute limits (per model, see AI Studio); the first
/// refusal pauses live words and the last check types everything.
const LIVE_EVERY_MS: u32 = 900;
const LIVE_MAX: usize = 2;
/// Typing waits this long at most for Ctrl, Alt, Shift and Win to be let go.
const KEYS_WAIT: Duration = Duration::from_secs(60);

/// What the typing thread does, in order.
enum Op {
    /// Erase this many characters, then type this.
    Live(usize, String),
    /// The last check: correct what was typed, then finish.
    Final(Fix),
    /// Nothing more to type (no speech, or the check failed): finish.
    End,
}

/// What the typing thread and the watcher share.
#[derive(Default)]
struct Flags {
    /// The person clicked or typed during the dictation: Teko no longer erases anything.
    foreign: AtomicBool,
    /// Teko is pressing keys right now (its own keys are not the person's).
    busy: AtomicBool,
    /// What the app holds may differ from what Teko meant to type (an erase was skipped).
    diverged: AtomicBool,
    /// Typing stopped for good (another window, a password field, a failure).
    blocked: AtomicBool,
    /// The typing thread is done (the watcher stops with it, after the last check).
    done: AtomicBool,
}

struct Session {
    id: u64,
    rec: Option<Recorder>,
    pressed: Instant,
    /// Listening after a short tap (stops on the next tap, Esc or 3 s of quiet).
    tapped: bool,
    live: Arc<Mutex<Live>>,
    ops: Sender<Op>,
}

static SESSION: Mutex<Option<Session>> = Mutex::new(None);
static NEXT: AtomicU64 = AtomicU64::new(1);
/// The last check of a dictation is running: a new one waits for it.
static FINISHING: AtomicBool = AtomicBool::new(false);

fn session() -> std::sync::MutexGuard<'static, Option<Session>> {
    SESSION.lock().unwrap_or_else(|e| e.into_inner())
}

fn current(id: u64) -> bool {
    session().as_ref().is_some_and(|s| s.id == id)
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

/// The shortcut went down: start listening, or, when a tap started it, stop.
pub fn press(app: &AppHandle) {
    {
        let s = session();
        if let Some(cur) = s.as_ref() {
            // A key held down repeats its press: only a new tap stops.
            if cur.tapped {
                let id = cur.id;
                drop(s);
                stop(app, id);
            }
            return;
        }
    }
    if FINISHING.load(Ordering::Acquire) {
        return;
    }
    let s = settings(app);
    // A UIA failure means "cannot tell": typing goes on. Only a positive answer refuses.
    let password = teko_win::uia::focused_is_password().unwrap_or(false);
    if let Some(code) = refusal(&s, bubble::needs_key(&s.provider), password) {
        return read_aloud::notice(app, code);
    }
    let hwnd = foreground::get();
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    let device = (!s.mic.is_empty()).then(|| s.mic.clone());
    let started =
        Recorder::start_with(device.clone(), listener(app, id)).or_else(|e| match (&device, &e) {
            (Some(_), AudioError::NoMicrophone) => Recorder::start_with(None, listener(app, id)),
            _ => Err(e),
        });
    let rec = match started {
        Ok(rec) => rec,
        Err(e) => {
            log(&format!("dictation microphone failed: {e}"));
            return read_aloud::notice(app, voice::mic_notice(&e));
        }
    };
    let (tx, rx) = channel();
    let flags = Arc::new(Flags::default());
    *session() = Some(Session {
        id,
        rec: Some(rec),
        pressed: Instant::now(),
        tapped: false,
        live: Arc::new(Mutex::new(Live::new())),
        ops: tx,
    });
    crate::sfx::play(app, Sfx::RecOn);
    pebble::cue(app, Cue::HoldStart);
    let a = app.clone();
    std::thread::spawn(move || along::dictate(&a, None));
    typer(app, hwnd, rx, flags.clone());
    watch(app, id, flags);
}

/// The shortcut was let go: after a hold, stop; after a short tap, keep listening.
pub fn release(app: &AppHandle) {
    let id = {
        let mut s = session();
        let Some(cur) = s.as_mut() else { return };
        if cur.tapped {
            return;
        }
        if cur.pressed.elapsed() < HOLD {
            cur.tapped = true;
            return;
        }
        cur.id
    };
    stop(app, id);
}

/// Microphone level and audio so far, about 20 times a second: Pebble's waves, the live
/// transcripts, and the end of a tapped dictation after 3 s of quiet.
fn listener(app: &AppHandle, id: u64) -> impl FnMut(f32, &[i16]) + Send + 'static {
    let a = app.clone();
    let mut meter = voice::meter(app);
    let mut endpoint = Endpoint::dictation();
    let (mut spoke, mut sent) = (false, 0usize);
    let live = Arc::new(LiveRequests {
        waiting: AtomicUsize::new(0),
        shown: AtomicUsize::new(0),
        paused: AtomicBool::new(false),
        window: Mutex::new(Window::new(SAMPLE_RATE as usize)),
    });
    let every = (LIVE_EVERY_MS * SAMPLE_RATE / 1000) as usize;
    // The engine on this PC writes the words once, at the end: running it every second would
    // keep the CPU busy for the whole dictation.
    let on = settings(app).voice_input != "local";
    move |level: f32, samples: &[i16]| {
        meter(level);
        let heard = endpoint.push(level);
        spoke |= heard == Heard::Speaking;
        if spoke
            && on
            && samples.len() >= sent.max(every) + every
            && live.waiting.load(Ordering::Acquire) < LIVE_MAX
            && !live.paused.load(Ordering::Acquire)
        {
            sent = samples.len();
            live.waiting.fetch_add(1, Ordering::AcqRel);
            let (base, start) = {
                let w = live.window.lock().unwrap_or_else(|e| e.into_inner());
                (w.base(), w.start())
            };
            let wav = teko_win::audio::wav(&samples[start..], SAMPLE_RATE);
            live_words(&a, id, wav, base, sent, live.clone());
        }
        if matches!(heard, Heard::Done | Heard::NoSpeech)
            && session().as_ref().is_some_and(|s| s.id == id && s.tapped)
        {
            // Stopping joins the capture thread this runs on: do it somewhere else.
            let a = a.clone();
            std::thread::spawn(move || stop(&a, id));
        }
    }
}

/// The live requests of one dictation.
struct LiveRequests {
    /// Requests not answered yet.
    waiting: AtomicUsize,
    /// How much audio (in samples) the newest answer used covers.
    shown: AtomicUsize,
    /// A request failed (quota, busy, network): no more live words, the last check types all.
    paused: AtomicBool,
    /// Which audio the next request sends, and the words before it.
    window: Mutex<Window>,
}

/// One live transcript of the window's audio up to sample `upto`, asked when the window was at
/// `base`. An answer about less audio than one already used, or asked before the window moved,
/// came back late and is dropped.
fn live_words(
    app: &AppHandle,
    id: u64,
    wav: Vec<u8>,
    base: usize,
    upto: usize,
    live: Arc<LiveRequests>,
) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let r = voice::transcribe_with(&app, &wav, LIVE).await;
        live.waiting.fetch_sub(1, Ordering::AcqRel);
        let raw = match r {
            Ok(raw) => raw,
            Err(m) if m == "no_speech" => return,
            Err(_) => return live.paused.store(true, Ordering::Release),
        };
        if live.shown.fetch_max(upto, Ordering::AcqRel) > upto {
            return;
        }
        let full = {
            let mut w = live.window.lock().unwrap_or_else(|e| e.into_inner());
            match w.answer(base, upto, &teko_core::dictation::clean(&raw)) {
                Some(full) => full,
                None => return,
            }
        };
        let s = session();
        let Some(cur) = s.as_ref().filter(|s| s.id == id) else {
            return;
        };
        let mut live = cur.live.lock().unwrap_or_else(|e| e.into_inner());
        let h = live.heard(&full);
        if h.erase > 0 || !h.type_now.is_empty() {
            let _ = cur.ops.send(Op::Live(h.erase, h.type_now));
        }
        along::dictated(&app, &live.typed(), &h.waiting);
    });
}

/// Esc stops the dictation; a click or a key the person presses is noted until the last check
/// is typed (Teko then never erases what it typed, since the cursor may have moved). The keys of
/// the shortcut itself do not count: a key still down just after Ctrl or Alt was let go is its tail.
fn watch(app: &AppHandle, id: u64, flags: Arc<Flags>) {
    let app = app.clone();
    std::thread::spawn(move || {
        let mut esc = input::escape_down();
        let mut shortcut = Instant::now();
        while !flags.done.load(Ordering::Acquire) {
            let down = input::escape_down();
            if down && !esc && current(id) {
                stop(&app, id);
            }
            esc = down;
            if input::modifiers_down() {
                shortcut = Instant::now();
            } else if shortcut.elapsed() > Duration::from_millis(300)
                && !flags.busy.load(Ordering::Acquire)
                && input::foreign_input()
            {
                flags.foreign.store(true, Ordering::Release);
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    });
}

/// The typing thread: keys go out one batch at a time, in order, into the window the dictation
/// started in.
fn typer(app: &AppHandle, hwnd: isize, rx: Receiver<Op>, flags: Arc<Flags>) {
    let app = app.clone();
    std::thread::spawn(move || {
        let mut checked = false;
        let mut typed_any = false;
        for op in rx {
            let last = matches!(op, Op::Final(_) | Op::End);
            if let Op::End = op {
                break;
            }
            if !flags.blocked.load(Ordering::Acquire) {
                if let Err(note) = ready(&app, hwnd, &mut checked) {
                    flags.blocked.store(true, Ordering::Release);
                    along::note(&app, note);
                }
            }
            if flags.blocked.load(Ordering::Acquire) {
                if last {
                    break;
                }
                continue;
            }
            let (erase, text) = match op {
                Op::Live(erase, text) => {
                    if erase > 0 && flags.foreign.load(Ordering::Acquire) {
                        // The cursor may have moved: keep the wrong word rather than erase blind.
                        flags.diverged.store(true, Ordering::Release);
                        (0, text)
                    } else {
                        (erase, text)
                    }
                }
                Op::Final(fix) => {
                    let safe = !flags.foreign.load(Ordering::Acquire)
                        && !flags.diverged.load(Ordering::Acquire);
                    if safe {
                        (fix.erase, fix.add)
                    } else {
                        (0, fix.tail)
                    }
                }
                Op::End => unreachable!(),
            };
            flags.busy.store(true, Ordering::Release);
            let mut r = Ok(());
            if erase > 0 {
                r = control::erase(hwnd, erase);
            }
            if r.is_ok() && !text.is_empty() {
                r = control::type_text(hwnd, &text);
                typed_any = true;
            }
            flags.busy.store(false, Ordering::Release);
            if let Err(e) = r {
                log(&format!("dictation typing failed: {e}"));
                flags.blocked.store(true, Ordering::Release);
                along::note(&app, "moved");
            }
            if last {
                break;
            }
        }
        flags.done.store(true, Ordering::Release);
        finished(&app, typed_any && !flags.blocked.load(Ordering::Acquire));
    });
}

/// Before keys go out: Ctrl, Alt, Shift and Win let go, the same window in front, and (once) no
/// password field under the cursor. Err is the card's notice.
fn ready(app: &AppHandle, hwnd: isize, checked: &mut bool) -> Result<(), &'static str> {
    if input::modifiers_down() {
        along::note(app, "keys");
        if !input::wait_modifiers_released(KEYS_WAIT) {
            return Err("keys");
        }
        along::note(app, "");
    }
    if foreground::get() != hwnd {
        return Err("moved");
    }
    if !*checked {
        *checked = true;
        if teko_win::uia::focused_is_password().unwrap_or(false) {
            return Err("password");
        }
    }
    Ok(())
}

/// Stop listening: the last check on the whole recording, then the typing thread finishes.
fn stop(app: &AppHandle, id: u64) {
    let Some(mut cur) = session().take().filter(|s| s.id == id) else {
        return;
    };
    FINISHING.store(true, Ordering::Release);
    crate::sfx::play(app, Sfx::RecOff);
    pebble::cue(app, Cue::Ask);
    along::note(app, "checking");
    let rec = cur.rec.take();
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let wav = match rec {
            Some(rec) => tauri::async_runtime::spawn_blocking(move || rec.stop()).await,
            None => return end(&cur, None),
        };
        let typed = cur.live.lock().unwrap_or_else(|e| e.into_inner()).typed();
        let wav = match wav {
            Ok(Ok(w)) if !voice::too_short(w.len()) => w,
            Ok(Ok(_)) => return end(&cur, None), // a fumbled tap: nothing to type
            other => {
                log(&format!("dictation recording failed: {other:?}"));
                return end(&cur, typed.is_empty().then_some(("mic_failed", &app)));
            }
        };
        let full = match voice::transcribe_with(&app, &wav, SYSTEM).await {
            Ok(t) => teko_core::dictation::clean(&t),
            Err(m) if m == "no_speech" => String::new(),
            Err(m) => {
                // What was typed live stays; the words still waiting are lost, so say why.
                let _ = app.notification().builder().title("Teko").body(&m).show();
                return end(&cur, None);
            }
        };
        if full.is_empty() && typed.is_empty() {
            return end(&cur, Some(("no_speech", &app)));
        }
        let fix = cur
            .live
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .finish(&full);
        let _ = cur.ops.send(Op::Final(fix));
    });
}

/// Ends without a last check; `notice` is said in the bubble.
fn end(cur: &Session, notice: Option<(&'static str, &AppHandle)>) {
    let _ = cur.ops.send(Op::End);
    if let Some((code, app)) = notice {
        failed(app, Some(code));
    }
}

/// The typing thread is done: the card goes away and Kumo says how it went.
fn finished(app: &AppHandle, typed: bool) {
    FINISHING.store(false, Ordering::Release);
    // A notice on the card (another window, a password field) stays a moment to be read.
    if along::has_note() {
        std::thread::sleep(Duration::from_millis(1800));
    }
    along::hide(app, "dictate");
    pebble::cue(app, if typed { Cue::Answer } else { Cue::Fail });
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
        let mut s = Settings {
            dictate_enabled: true,
            ..Settings::default()
        };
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

    #[test]
    fn both_prompts_ask_to_drop_corrections_and_other_voices() {
        for p in [SYSTEM, LIVE] {
            assert!(p.contains("corrects themselves"), "{p}");
            assert!(p.contains("other voices"), "{p}");
            assert!(p.contains("[no speech]"), "{p}");
        }
        assert!(LIVE.contains("middle of a word"));
    }
}
