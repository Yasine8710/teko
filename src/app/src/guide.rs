//! Guide: the voice command "show me how", and Ask's "do it for me". Teko reads the names of the
//! controls in the window in front (never what is typed in them), asks the AI for the next steps,
//! and either points at them (Show me: the person clicks) or drives the person's real pointer to
//! them (Do it for me): it glides, clicks, types and scrolls while the overlay draws the chosen
//! style (setting `guide_style`: Comet, Route map or Halo) and plays its sounds. Do it for me also
//! sends a picture of that one window so the AI can read the page. Buttons that send, submit, pay
//! or delete wait for the person's yes; bank and sign-in windows stay the person's. Moving the
//! mouse or pressing Esc takes the pointer back at once.
//! The pure parts live in `teko_core::guide` and `teko_core::glide`.

use crate::bubble::{ai_config, ai_request};
use crate::{log, pebble, read_aloud, sfx, State};
use serde_json::{json, Value};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::SeqCst};
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};
use tauri::{
    AppHandle, Emitter, Manager, PhysicalPosition, PhysicalSize, WebviewUrl, WebviewWindow,
    WebviewWindowBuilder,
};
use teko_ai::{stream_resilient, CancellationToken, Part};
use teko_core::glide;
use teko_core::guide::{self, Act, Allowed, Element, Mode, ParseError, Raw, Reply, Step, Style};
use teko_core::settings::{self as settings_file, Settings};
use teko_core::sfx::Sfx;
use teko_win::{control, foreground, input, mouse, pointer, screen, uia};

const LABEL: &str = "guide";
/// Most UI nodes read from the window.
const NODES: usize = 600;
/// How long one step waits for the person before Teko gives up.
const WAIT: Duration = Duration::from_secs(90);
/// Let the voice command card settle before the first pointer appears.
const SETTLE: Duration = Duration::from_millis(600);
/// How long the closing card stays.
const LINGER: Duration = Duration::from_millis(3200);
/// A click this close to a control (pixels) still counts as a click on it.
const SLACK: i32 = 6;
/// Pebble's size in pixels, as far as placing it beside a control needs.
const PEBBLE: i32 = 96;
/// Kumo's flight beside a control takes about 300 ms and a squash: then it looks at the control.
const LANDED: Duration = Duration::from_millis(420);
/// Do it for me: after a press that changes the screen, before it is read again.
const AFTER_ACT: Duration = Duration::from_millis(200);
/// Longest edge of the window picture sent in Do it for me (pixels).
const PICTURE_EDGE: u32 = 1024;
/// A window read ahead (while the AI plans the job) is used when it is this fresh.
const FRESH: Duration = Duration::from_secs(5);

/// The current run; 0 when none. A newer run or a stop makes older ones give up.
static RUN: AtomicU64 = AtomicU64::new(0);
/// The last event sent to the overlay, for a page that loads after it was sent.
static LAST: Mutex<Option<Value>> = Mutex::new(None);
/// The card picked on the choice screen, set by `guide_choice`.
static PICK: Mutex<Option<Mode>> = Mutex::new(None);
/// The "Always do this" switch on the choice screen.
static ALWAYS: AtomicBool = AtomicBool::new(false);
/// The answer on the "press it?" card, set by `guide_confirm`.
static CONFIRM: Mutex<Option<bool>> = Mutex::new(None);
/// A window read ahead by `prefetch`: (window, when, controls, picture).
/// A read without a picture (Ask, read while the person types) stays good this long: the window
/// behind the bubble does not change while they type.
const FRESH_ASK: Duration = Duration::from_secs(60);
type Read = (isize, Instant, Vec<uia::UiNode>, Option<Vec<u8>>);
static PREFETCH: Mutex<Option<Read>> = Mutex::new(None);

fn live(id: u64) -> bool {
    RUN.load(SeqCst) == id
}

fn settings(app: &AppHandle) -> Settings {
    app.state::<State>()
        .0
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
}

enum End {
    /// The goal was reached.
    Done,
    /// Something to tell the person.
    Notice(String),
    /// The person pressed Esc.
    Stopped,
    /// A newer guide or a stop took over.
    Superseded,
    /// Ask (Free): the answer for the person, shown in the bubble.
    Answer(String),
    /// Ask (Free): an order for the voice command system (volume, timer, files...).
    Command(String),
    /// Ask (Free): the person wants to be shown or taught: the guide takes over.
    Guide(String),
}

/// Starts showing the way to `goal` in the window the person is using. Returns at once.
/// `mode`: how the person already said it should run ("do it for me"); `None` asks or follows
/// the `guide_mode` setting.
pub fn begin(app: &AppHandle, target: isize, goal: String, mode: Option<Mode>) {
    start(app, target, goal, mode, 0);
}

/// Ask: Teko does `goal` on its own, starting in window `target` (Free). `reply`: the bubble run
/// that shows the answer when the order was a question.
pub fn begin_free(app: &AppHandle, target: isize, goal: String, reply: u64) {
    start(app, target, goal, Some(Mode::Free), reply);
}

/// The steps of the last Ask job that reached its goal, for "save that as a routine" (#124).
static LAST_DONE: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

fn start(app: &AppHandle, target: isize, goal: String, mode: Option<Mode>, reply: u64) {
    let id = RUN.fetch_add(1, SeqCst) + 1;
    let app = app.clone();
    std::thread::spawn(move || {
        let end = run(&app, id, target, &goal, mode);
        if mode == Some(Mode::Free) && matches!(end, End::Done) {
            let steps = std::mem::take(&mut *LAST_DONE.lock().unwrap_or_else(|e| e.into_inner()));
            crate::routine::remember(&goal, steps);
        }
        let answer = match &end {
            End::Answer(t) => Some((goal.clone(), t.clone())),
            _ => None,
        };
        if matches!(end, End::Answer(_) | End::Command(_) | End::Guide(_))
            && RUN.compare_exchange(id, 0, SeqCst, SeqCst).is_ok()
        {
            hide(&app);
        }
        // The hidden Ask bubble: it shows the answer, or closes.
        crate::bubble::agent_end(&app, reply, answer);
        let text = match end {
            End::Superseded | End::Answer(_) => return,
            End::Command(order) => {
                return crate::agent::from_text(&app, order, foreground::get());
            }
            // Show me or Do it for me (choice screen or the guide_mode setting), with its tour.
            End::Guide(what) => return begin(&app, foreground::get(), what, None),
            End::Stopped => None,
            End::Done => Some((true, "That's it. You're done.".to_string())),
            End::Notice(t) => Some((false, t)),
        };
        if let Some((ok, text)) = text.filter(|_| live(id)) {
            emit(&app, "guide://end", json!({"ok": ok, "text": text}));
            let until = Instant::now() + LINGER;
            while live(id) && Instant::now() < until {
                std::thread::sleep(Duration::from_millis(50));
            }
        }
        if RUN.compare_exchange(id, 0, SeqCst, SeqCst).is_ok() {
            hide(&app);
        }
    });
}

fn hide(app: &AppHandle) {
    if let Some(w) = app.get_webview_window(LABEL) {
        let _ = w.hide();
    }
    *LAST.lock().unwrap_or_else(|e| e.into_inner()) = None;
    pebble::fly(app, None);
    let _ = app.run_on_main_thread(|| pebble::look(None));
    read_aloud::stop_speech(app.clone());
}

fn emit(app: &AppHandle, event: &str, payload: Value) {
    *LAST.lock().unwrap_or_else(|e| e.into_inner()) =
        Some(json!({"event": event, "payload": payload.clone()}));
    let _ = app.emit_to(LABEL, event, payload);
}

/// What the overlay page missed: the last event, when it loaded late.
#[tauri::command]
pub fn guide_state() -> Option<Value> {
    LAST.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

/// Shows the way to `goal` in the window in front, without the voice command (for tests and
/// for a button that wants to start a guide).
#[tauri::command]
pub fn guide_start(app: AppHandle, goal: String) -> Result<(), String> {
    let goal = goal.trim();
    if goal.is_empty() || goal.chars().count() > 200 {
        return Err("Say what you want to learn, in a few words.".into());
    }
    begin(&app, foreground::get(), goal.to_string(), None);
    Ok(())
}

/// The choice screen: `mode` is "click" or "teko" when a card was pressed, empty when only the
/// "Always do this" switch changed.
#[tauri::command]
pub fn guide_choice(mode: String, always: bool) {
    ALWAYS.store(always, SeqCst);
    let m = Mode::from_setting(&mode);
    if m != Mode::Ask {
        *PICK.lock().unwrap_or_else(|e| e.into_inner()) = Some(m);
    }
}

/// The "press it?" card in Do it for me: yes presses the button, no stops there.
#[tauri::command]
pub fn guide_confirm(yes: bool) {
    *CONFIRM.lock().unwrap_or_else(|e| e.into_inner()) = Some(yes);
}

/// Reads window `h` (controls and, `pic`, a picture) ahead, while the AI is still planning a
/// typed job or the person types in Ask, so the job that follows starts sooner. Returns at once.
pub fn prefetch(h: isize, pic: bool) {
    if h == 0 {
        return;
    }
    std::thread::spawn(move || {
        let nodes = uia::snapshot_visible(h, NODES).unwrap_or_default();
        let pic = nodes
            .first()
            .filter(|_| pic)
            .and_then(|n| picture(n.rect.x, n.rect.y, n.rect.w, n.rect.h));
        *PREFETCH.lock().unwrap_or_else(|e| e.into_inner()) = Some((h, Instant::now(), nodes, pic));
    });
}

/// Opens the connection to the AI ahead (TLS and all), while the person types in Ask, so the
/// first look does not pay for it. Returns at once.
pub fn warm(app: &AppHandle) {
    if let Ok(cfg) = ai_config(&settings(app)) {
        tauri::async_runtime::spawn(async move {
            let _ = teko_ai::list_models(&cfg).await;
        });
    }
}

/// A PNG of one window's rectangle, at most PICTURE_EDGE pixels on its longest edge.
fn picture(x: i32, y: i32, w: i32, h: i32) -> Option<Vec<u8>> {
    if w <= 0 || h <= 0 {
        return None;
    }
    let img = screen::capture_rect(x, y, w, h)
        .map_err(|e| log(&format!("guide: no window picture: {e}")))
        .ok()?;
    screen::encode_png(&screen::downscale(&img, PICTURE_EDGE)).ok()
}

/// Stops the guide and hides the overlay.
#[tauri::command]
pub fn guide_stop(app: AppHandle) {
    RUN.fetch_add(1, SeqCst);
    hide(&app);
}

fn run(app: &AppHandle, id: u64, target: isize, goal: &str, said: Option<Mode>) -> End {
    let s = settings(app);
    let wanted = said.unwrap_or_else(|| Mode::from_setting(&s.guide_mode));
    if !s.guide_enabled && wanted != Mode::Free {
        return End::Notice("Guide is off. Turn it on in Settings > Voice.".into());
    }
    let Ok(cfg) = ai_config(&s) else {
        return End::Notice("Guide needs an AI key. Add one in Settings > AI.".into());
    };
    // Show me: the first look runs while the voice card settles and the choice screen is up.
    // Do it for me looks on its own, streaming its steps.
    let first = (!matches!(wanted, Mode::Teko | Mode::Free)).then(|| {
        let (cfg, goal, lang) = (cfg.clone(), goal.to_string(), s.ui_lang.clone());
        std::thread::spawn(move || look(target, &cfg, &goal, &lang, &[]))
    });
    let mode = match wanted {
        Mode::Ask => {
            std::thread::sleep(SETTLE);
            match choose(app, id, goal) {
                Ok(m) => m,
                Err(end) => return end,
            }
        }
        m => m,
    };
    if matches!(mode, Mode::Teko | Mode::Free) {
        // A first look made before the choice is a Show me look (no picture): Teko looks again.
        return drive(app, id, &s, &cfg, target, goal, mode == Mode::Free);
    }
    let mut shown: Vec<String> = Vec::new();
    let mut first = first;
    for _ in 0..guide::MAX_ROUNDS {
        if !live(id) {
            return End::Superseded;
        }
        let looked = match first.take() {
            Some(t) => t
                .join()
                .unwrap_or_else(|_| Err("I couldn't read the window.".into())),
            None => {
                let h = match foreground::get() {
                    0 => target,
                    h => h,
                };
                look(h, &cfg, goal, &s.ui_lang, &shown)
            }
        };
        let (_, _, _, els, reply) = match looked {
            Ok(l) => l,
            Err(m) => return End::Notice(m),
        };
        for step in &reply.steps {
            if !live(id) {
                return End::Superseded;
            }
            let el = step
                .target
                .and_then(|t| els.iter().find(|e| e.id == t))
                .cloned();
            match point_at(
                app,
                id,
                &s,
                shown.len() as u32 + 1,
                step,
                el.as_ref(),
                By::Person,
                None,
            ) {
                Wait::Next | Wait::Due => {}
                Wait::Stop => return End::Stopped,
                Wait::TimedOut => {
                    return End::Notice("I stopped waiting. Ask again when you are ready.".into())
                }
                Wait::Superseded => return End::Superseded,
            }
            shown.push(step.say.clone());
            if el.is_some() {
                break; // the screen changed under the person's click: look again before the next step
            }
        }
        if reply.done {
            return End::Done;
        }
        std::thread::sleep(Duration::from_millis(500));
    }
    End::Notice("That took more steps than I can follow. Try a smaller goal.".into())
}

/// Do it for me: Teko drives the person's pointer through the job while they watch. One look at
/// the window gives every step it can do on that screen; the steps arrive one by one while the AI
/// still writes, and Teko starts on the first at once. It looks again only after a step that
/// changes the screen; in a tour the next look already runs while Teko explains.
fn drive(
    app: &AppHandle,
    id: u64,
    s: &Settings,
    cfg: &teko_ai::ProviderConfig,
    target: isize,
    goal: &str,
    free: bool,
) -> End {
    if free {
        // The Ask bubble just hid: the window the person was using takes the keys again.
        foreground::restore(target, Duration::from_millis(600));
    } else if foreground::input_blocked(target) {
        return End::Notice(
            "That window runs as administrator, so Windows won't let me use the pointer there."
                .into(),
        );
    }
    let mut d = Drive {
        app,
        id,
        style: Style::from_setting(&s.guide_style),
        text: guide::text_style(&s.guide_text),
        presses: 0,
        hands: mouse::hand_moves(),
        origin: PhysicalPosition::new(0, 0),
        esc: input::escape_down(),
        free,
    };
    sfx::play(app, Sfx::TakeOn);
    let mut done: Vec<String> = Vec::new();
    // The same click or typing again on a screen that did not change: the AI is told once, then
    // Teko stops.
    let (mut last, mut stuck): (Option<String>, Option<String>) = (None, None);
    // A tour's next look, started on the same screen while Teko still explains this one.
    let mut ahead: Option<Feed> = None;
    // After a step that changed the screen: the look that planned it (it may still be writing
    // steps for the new screen), and those planned steps not done yet.
    let mut carry: Option<Feed> = None;
    let mut pending: VecDeque<Step> = VecDeque::new();
    // Free: the AI asked to see the window ("look"): the next read takes a picture.
    let mut look = false;
    let rounds = if free {
        guide::MAX_ROUNDS * 3
    } else {
        guide::MAX_ROUNDS
    };
    'rounds: for round in 0..rounds {
        if let Some(end) = d.check() {
            return end;
        }
        // Do it for me always sends a picture; Free only when the AI asked for one (it costs
        // the AI 2 to 3 s of the look).
        let pic = !free || std::mem::take(&mut look);
        let mut feed = match ahead.take() {
            Some(f) => f,
            None => {
                let h = match foreground::get() {
                    0 => target,
                    h => h,
                };
                if carry.is_some() || !pending.is_empty() {
                    // The AI already planned this screen: read it, and when the planned controls
                    // are there, go on at once without asking again.
                    let seen = Arc::new(read_window(h, pic));
                    if let Some(mut c) = carry.take() {
                        match d.planned_rest(&mut c) {
                            Ok(more) => pending.extend(more),
                            Err(end) => return end,
                        }
                    }
                    let steps = guide::take_planned(&mut pending, &seen.els);
                    if steps.is_empty() {
                        d.thinking();
                        Feed::start(
                            Some(seen),
                            h,
                            cfg,
                            goal,
                            &s.ui_lang,
                            done.clone(),
                            stuck.clone(),
                            free,
                        )
                    } else {
                        log(&format!(
                            "guide: {} planned steps, no new look",
                            steps.len()
                        ));
                        Feed::ready(seen, steps)
                    }
                } else {
                    d.thinking();
                    Feed::start(
                        (free && pic).then(|| Arc::new(read_window(h, true))),
                        h,
                        cfg,
                        goal,
                        &s.ui_lang,
                        done.clone(),
                        stuck.clone(),
                        free,
                    )
                }
            }
        };
        let seen = match d.next(&mut feed) {
            Ok(Msg::Seen(seen)) => seen,
            Ok(Msg::End(Err(m))) => return End::Notice(m),
            Ok(_) => return End::Notice("I couldn't read the window.".into()),
            Err(end) => return end,
        };
        if round == 0 {
            perch(app, d.style, seen.frame);
        }
        let (h, title, frame, els) = (seen.h, seen.title.as_str(), seen.frame, &seen.els);
        let mut first = true;
        let finished = loop {
            let step = match d.next(&mut feed) {
                Ok(Msg::Step(st)) => st,
                Ok(Msg::End(Ok(fin))) => break Some(fin),
                Ok(Msg::End(Err(m))) => return End::Notice(m),
                Ok(Msg::Seen(_)) => continue,
                Err(end) => return end,
            };
            let mut step = step;
            // A step the AI named for this screen (not numbered): find its control here.
            if step.target.is_none() {
                step.target = step
                    .expect
                    .as_deref()
                    .and_then(|n| guide::find_expected(els, n));
            }
            let step = &step;
            if std::mem::take(&mut first) {
                let sig = (!matches!(step.act, Act::Scroll(_) | Act::Key(_))).then(|| {
                    let name = step
                        .target
                        .and_then(|t| els.iter().find(|e| e.id == t))
                        .map(|e| e.name.as_str());
                    // With the controls in view and where they are: a "Next" on a new page is not stuck.
                    format!("{:?}|{:?}|{:?}", step.act, name, els)
                });
                if sig.is_some() && sig == last {
                    if stuck.is_some() {
                        return End::Notice(
                            "I'm stuck on this screen: the same step changes nothing. Scroll or open the right page, then ask again."
                                .into(),
                        );
                    }
                    log("guide: same step again, asking for another way");
                    stuck = Some(step.say.clone());
                    (ahead, carry) = (None, None);
                    pending.clear();
                    continue 'rounds;
                }
                (last, stuck) = (sig, None);
            }
            let el = step
                .target
                .and_then(|t| els.iter().find(|e| e.id == t))
                .cloned();
            let n = done.len() as u32 + 1;
            let middle = |e: &Element| (e.x + e.w / 2, e.y + e.h / 2);
            let anchor = el
                .as_ref()
                .map(middle)
                .or_else(|| frame.map(|(x, y, w, h)| (x + w / 2, y + h / 2)));
            let kind = el.as_ref().map_or("nothing", |e| e.kind.as_str());
            log(&format!("guide: step {} on {kind}", step.act.label()));
            // Free: what is in front before the step, to see when it has taken effect.
            let before = free.then(|| {
                let f = foreground::get();
                (f, foreground::title(f))
            });
            match (&step.act, el.as_ref()) {
                (Act::Answer(t), _) => return End::Answer(t.clone()),
                (Act::Look, _) => look = true,
                (Act::Command(t), _) => return End::Command(t.clone()),
                (Act::Guide(t), _) => return End::Guide(t.clone()),
                (Act::Combo(keys), _) => {
                    if yours_now(h) {
                        return End::Notice(YOURS.into());
                    }
                    d.show(n, step, el.as_ref(), frame, anchor.unwrap_or((0, 0)));
                    sfx::play(app, Sfx::Key);
                    if let Err(e) = control::press_keys(h, keys) {
                        return End::Notice(e);
                    }
                }
                (Act::Open(what), _) => {
                    d.show(n, step, None, frame, anchor.unwrap_or((0, 0)));
                    if let Err(e) = control::open(what) {
                        return End::Notice(e);
                    }
                }
                (Act::Type { text, .. }, None) if free => {
                    // No box named: type where the cursor already is.
                    if yours_now(h) {
                        return End::Notice(YOURS.into());
                    }
                    d.show(n, step, None, frame, anchor.unwrap_or((0, 0)));
                    if let Err(e) = control::type_text(h, text) {
                        return End::Notice(e);
                    }
                }
                (Act::Key(keys), _) => {
                    if yours_now(h) {
                        return End::Notice(YOURS.into());
                    }
                    d.show(n, step, el.as_ref(), frame, anchor.unwrap_or((0, 0)));
                    sfx::play(app, Sfx::Key);
                    if let Err(e) = control::press_keys(h, keys) {
                        return End::Notice(e);
                    }
                }
                (Act::Explain, _) => {
                    // A tour stop: glide there, the text writes itself in, it stays HOLD_MS, go on.
                    let at = el
                        .as_ref()
                        .map(|e| (e.x + (e.w / 2).min(40), e.y + e.h * 5 / 8))
                        .or(anchor)
                        .unwrap_or_else(|| input::cursor_pos().unwrap_or((0, 0)));
                    d.stage(at);
                    if let Err(end) = d.glide_to(at) {
                        return end;
                    }
                    d.show(n, step, el.as_ref(), frame, at);
                    let until = Instant::now()
                        + Duration::from_millis(guide::type_ms(&step.say) + guide::HOLD_MS);
                    while Instant::now() < until {
                        if let Some(end) = d.check() {
                            return end;
                        }
                        feed.pump();
                        // The whole tour of this screen is known and nothing here changes the
                        // screen: the next look starts now, on the same read, while Teko explains.
                        if ahead.is_none()
                            && carry.is_none()
                            && pending.is_empty()
                            && feed.ended == Some(false)
                            && feed.planned.iter().all(|p| p.act == Act::Explain)
                        {
                            let mut shown = done.clone();
                            shown.extend(
                                feed.planned[feed.popped - 1..]
                                    .iter()
                                    .map(|p| p.say.clone()),
                            );
                            ahead = Some(Feed::start(
                                Some(seen.clone()),
                                h,
                                cfg,
                                goal,
                                &s.ui_lang,
                                shown,
                                None,
                                free,
                            ));
                        }
                        std::thread::sleep(Duration::from_millis(30));
                    }
                }
                (Act::Scroll(notches), _) => {
                    let at = anchor.unwrap_or_else(|| input::cursor_pos().unwrap_or((0, 0)));
                    d.show(n, step, None, frame, at);
                    if let Err(end) = d.glide_to(at) {
                        return end;
                    }
                    pointer::wheel(*notches);
                }
                (Act::Click | Act::Type { .. }, Some(e)) => {
                    let at = middle(e);
                    let may = if free {
                        guide::allowed_free(title)
                    } else {
                        guide::allowed(e, &step.act, title)
                    };
                    match may {
                        Allowed::Yours => {
                            match point_at(app, id, s, n, step, Some(e), By::Yours, frame) {
                                // the person's own click is not taking the mouse from Teko
                                Wait::Next | Wait::Due => d.hands = mouse::hand_moves(),
                                Wait::Stop => return End::Stopped,
                                Wait::TimedOut => {
                                    return End::Notice(
                                        "I stopped waiting. Ask again when you are ready.".into(),
                                    )
                                }
                                Wait::Superseded => return End::Superseded,
                            }
                            done.push(step.say.clone());
                            break None; // the person's click changes the screen
                        }
                        Allowed::AskFirst => {
                            d.show(n, step, Some(e), frame, at);
                            if let Err(end) = d.glide_to(at) {
                                return end;
                            }
                            match d.confirm(e) {
                                Ok(true) => {}
                                Ok(false) => {
                                    return End::Notice(format!(
                                        "I stopped before \u{201c}{}\u{201d}. Everything before it is done.",
                                        e.name
                                    ))
                                }
                                Err(end) => return end,
                            }
                        }
                        Allowed::Yes => d.show(n, step, Some(e), frame, at),
                    }
                    if let Err(end) = d.glide_to(at).and_then(|()| d.press(at)) {
                        return end;
                    }
                    if let Act::Type { text, clear } = &step.act {
                        if let Err(end) = d.type_in(h, text, *clear) {
                            return end;
                        }
                    }
                }
                _ if free => {} // nothing to do, and no time to read it
                _ => {
                    // Nothing to press: show the step long enough to read it.
                    d.show(n, step, el.as_ref(), frame, anchor.unwrap_or((0, 0)));
                    let read = Duration::from_millis(
                        (900 + 25 * step.say.chars().count() as u64).min(2500),
                    );
                    if let Some(end) = d.pause(read.as_millis() as u64) {
                        return end;
                    }
                }
            }
            done.push(step.say.clone());
            if guide::looks_again(el.as_ref(), &step.act) {
                match before {
                    Some(b) => settle(b, &step.act),
                    None => std::thread::sleep(AFTER_ACT),
                }
                break None;
            }
        };
        if finished == Some(true) {
            sfx::play(app, Sfx::AllDone);
            if d.free {
                *LAST_DONE.lock().unwrap_or_else(|e| e.into_inner()) = done.clone();
            }
            return End::Done;
        }
        if finished.is_none() {
            // The screen changed mid-answer: the rest of it may plan the new screen.
            carry = Some(feed);
        }
    }
    End::Notice("That took more steps than I can follow. Try a smaller goal.".into())
}

/// One Do it for me run: the style, how many presses so far, the person's mouse count (to
/// notice the person taking the mouse back), and the overlay's screen origin.
struct Drive<'a> {
    app: &'a AppHandle,
    id: u64,
    style: Style,
    /// How the step text writes itself in (setting `guide_text`).
    text: &'static str,
    presses: usize,
    /// `mouse::hand_moves` when Teko took the pointer: a change means the person's hand moved,
    /// clicked or scrolled the mouse (Teko's own moves and clicks never count).
    hands: u64,
    origin: PhysicalPosition<i32>,
    /// Esc was down at the last check: only a new press stops.
    esc: bool,
    /// Ask (Free): no glides, no reading pauses, no typing show.
    free: bool,
}

impl Drive<'_> {
    fn rel(&self, (x, y): (i32, i32)) -> Value {
        json!({"x": x - self.origin.x, "y": y - self.origin.y})
    }

    /// Puts the click-through overlay over the screen that holds `at`.
    fn stage(&mut self, at: (i32, i32)) {
        if let Some((win, origin, _, _)) = cover(self.app, at) {
            let _ = win.set_ignore_cursor_events(true);
            let _ = win.show();
            self.origin = origin;
        }
    }

    /// Stops for a newer run, a new Esc press, or the person moving the mouse.
    fn check(&mut self) -> Option<End> {
        if !live(self.id) {
            return Some(End::Superseded);
        }
        let esc = input::escape_down();
        let pressed = esc && !self.esc;
        self.esc = esc;
        if pressed {
            return Some(End::Stopped);
        }
        if mouse::hand_moves() == self.hands {
            return None;
        }
        log("guide: the person's own mouse moved: letting go");
        Some(End::Notice(
            "You moved the mouse, so I let go. Ask again to carry on.".into(),
        ))
    }

    /// The next message of a running look, waiting while noticing Esc, the mouse and newer runs.
    /// "Looking at the window" shows only when the wait is longer than a blink.
    fn next(&mut self, f: &mut Feed) -> Result<Msg, End> {
        let start = Instant::now();
        let mut said = false;
        loop {
            f.pump();
            if let Some(m) = f.buf.pop_front() {
                if matches!(m, Msg::Step(_)) {
                    f.popped += 1;
                }
                return Ok(m);
            }
            if let Some(end) = self.check() {
                return Err(end);
            }
            if !said && start.elapsed() > Duration::from_millis(150) {
                self.thinking();
                said = true;
            }
            match f.rx.recv_timeout(Duration::from_millis(20)) {
                Ok(m) => f.note(m),
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => {
                    return Err(End::Notice("I couldn't read the window.".into()))
                }
            }
        }
    }

    /// The rest of a look whose screen changed under it: the steps it planned for the new
    /// screen (named, not numbered), once it has ended.
    fn planned_rest(&mut self, f: &mut Feed) -> Result<Vec<Step>, End> {
        let mut out = Vec::new();
        loop {
            match self.next(f)? {
                Msg::Step(st) if st.expect.is_some() => out.push(st),
                Msg::Step(_) | Msg::Seen(_) => {}
                Msg::End(_) => return Ok(out),
            }
        }
    }

    /// Waits `ms` while still noticing Esc, the mouse and newer runs.
    fn pause(&mut self, ms: u64) -> Option<End> {
        let until = Instant::now() + Duration::from_millis(ms);
        while Instant::now() < until {
            if let Some(end) = self.check() {
                return Some(end);
            }
            std::thread::sleep(Duration::from_millis(30));
        }
        None
    }

    /// The spinning arc on the pointer while the AI looks at the window ("just wait").
    fn thinking(&mut self) {
        let at = input::cursor_pos().unwrap_or((0, 0));
        self.stage(at);
        emit(
            self.app,
            "guide://think",
            json!({"at": self.rel(at), "style": self.style.name()}),
        );
    }

    fn show(
        &mut self,
        n: u32,
        step: &Step,
        el: Option<&Element>,
        frame: Option<(i32, i32, i32, i32)>,
        at: (i32, i32),
    ) {
        self.stage(at);
        let o = self.origin;
        emit(
            self.app,
            "guide://show",
            json!({
                "n": n,
                "say": step.say,
                "from": Value::Null,
                "to": el.map_or(Value::Null, |e| json!({"x": e.x - o.x, "y": e.y - o.y, "w": e.w, "h": e.h})),
                "by": "teko",
                "drive": true,
                "style": self.style.name(),
                "text": self.text,
                "type_ms": guide::type_ms(&step.say),
                "read": 0,
                "frame": frame.map_or(Value::Null, |(x, y, w, h)| json!({"x": x - o.x, "y": y - o.y, "w": w, "h": h})),
            }),
        );
    }

    /// Glides the real pointer to `to`; the overlay draws the same curve at the same time.
    fn glide_to(&mut self, to: (i32, i32)) -> Result<(), End> {
        if let Some(end) = self.check() {
            return Err(end);
        }
        if self.free {
            pointer::place(to.0, to.1);
            return Ok(());
        }
        let from = input::cursor_pos().unwrap_or(to);
        let g = glide::plan(from, to);
        emit(
            self.app,
            "guide://move",
            json!({"from": self.rel(g.from), "to": self.rel(g.to), "ctrl": self.rel(g.ctrl), "ms": g.ms, "style": self.style.name()}),
        );
        if let Some(sound) = self.style.move_sound().filter(|_| g.ms > 0) {
            sfx::play(self.app, sound);
        }
        let start = Instant::now();
        loop {
            let t = start.elapsed().as_millis() as u32;
            let p = g.at(t);
            pointer::place(p.0, p.1);
            // Where it really landed: Windows keeps the pointer on a screen, so a point past the
            // edge lands elsewhere, and that is not the person moving it.

            if t >= g.ms {
                return Ok(());
            }
            std::thread::sleep(Duration::from_millis(7));
            if let Some(end) = self.check() {
                return Err(end);
            }
        }
    }

    /// A left click where the pointer is, with the style's ripple or stop and sound.
    fn press(&mut self, at: (i32, i32)) -> Result<(), End> {
        if let Some(end) = self.check() {
            return Err(end);
        }
        self.presses += 1;
        emit(
            self.app,
            "guide://tap",
            json!({"at": self.rel(at), "n": self.presses, "style": self.style.name()}),
        );
        sfx::play(self.app, self.style.click_sound(self.presses - 1));
        if pointer::click() {
            Ok(())
        } else {
            Err(End::Notice("Windows didn't let me click there.".into()))
        }
    }

    /// Types into the box just clicked, a few letters at a time so the person sees it happen
    /// (about 1.5 s at most). `clear` replaces what the box held; otherwise the text goes at the end.
    fn type_in(&mut self, h: isize, text: &str, clear: bool) -> Result<(), End> {
        std::thread::sleep(Duration::from_millis(if self.free { 40 } else { 80 })); // the box takes the focus
        control::press_keys(h, if clear { "ctrl+a" } else { "ctrl+end" }).map_err(End::Notice)?;
        if self.free {
            return control::type_text(h, text).map_err(End::Notice);
        }
        let chars: Vec<char> = text.chars().collect();
        let size = (chars.len() / 60).max(2);
        for (i, part) in chars.chunks(size).enumerate() {
            if let Some(end) = self.check() {
                return Err(end);
            }
            control::type_text(h, &part.iter().collect::<String>()).map_err(End::Notice)?;
            if i % 2 == 0 {
                sfx::play(self.app, Sfx::Key);
            }
            std::thread::sleep(Duration::from_millis(22));
        }
        Ok(())
    }

    /// The "press it?" card beside a button that sends, submits, pays or deletes. The overlay
    /// takes clicks only while it is up; Enter says yes, Esc says no.
    fn confirm(&mut self, e: &Element) -> Result<bool, End> {
        let at = (e.x + e.w / 2, e.y + e.h / 2);
        let Some((win, origin, _, _)) = cover(self.app, at) else {
            return Ok(false);
        };
        self.origin = origin;
        *CONFIRM.lock().unwrap_or_else(|e| e.into_inner()) = None;
        let _ = win.set_ignore_cursor_events(false);
        emit(
            self.app,
            "guide://confirm",
            json!({"name": e.name, "to": {"x": e.x - origin.x, "y": e.y - origin.y, "w": e.w, "h": e.h}}),
        );
        sfx::play(self.app, Sfx::YourTurn);
        let start = Instant::now();
        let (mut esc, mut enter) = (input::escape_down(), input::enter_down());
        let answer = loop {
            if !live(self.id) {
                break Err(End::Superseded);
            }
            if let Some(yes) = CONFIRM.lock().unwrap_or_else(|e| e.into_inner()).take() {
                break Ok(yes);
            }
            let (e_now, n_now) = (input::escape_down(), input::enter_down());
            if e_now && !esc {
                break Ok(false);
            }
            if n_now && !enter {
                break Ok(true);
            }
            (esc, enter) = (e_now, n_now);
            if start.elapsed() > WAIT {
                break Err(End::Notice(
                    "I stopped waiting. Ask again when you are ready.".into(),
                ));
            }
            std::thread::sleep(Duration::from_millis(30));
        };
        let _ = win.set_ignore_cursor_events(true);
        emit(self.app, "guide://confirmed", json!({}));
        self.hands = mouse::hand_moves(); // the person may use the mouse to answer the card
        self.esc = input::escape_down();
        answer
    }
}

/// Where Kumo waits while Teko drives: on the window's top corner (Comet), its bottom-left corner
/// (Route map), or at home (Halo: the name tag on the pointer is enough).
fn perch(app: &AppHandle, style: Style, frame: Option<(i32, i32, i32, i32)>) {
    let at = match (style, frame) {
        (Style::Halo, _) | (_, None) => None,
        (Style::Comet, Some((x, y, w, _))) => Some((x + w - PEBBLE - 8, y - PEBBLE + 18)),
        (Style::Route, Some((x, y, _, h))) => Some((x + 8, y + h - PEBBLE - 8)),
    };
    let at = at.map(|(x, y)| {
        match app
            .monitor_from_point(f64::from(x), f64::from(y))
            .ok()
            .flatten()
        {
            Some(m) => {
                let (o, sz) = (*m.position(), *m.size());
                (
                    x.clamp(o.x, o.x + sz.width as i32 - PEBBLE),
                    y.clamp(o.y, o.y + sz.height as i32 - PEBBLE),
                )
            }
            None => (x, y.max(0)),
        }
    });
    pebble::fly(app, at);
}

/// Keys and typing with no named box land in whatever window is in front now, which may not be
/// the one Teko read: a bank, sign-in or command window there stays the person's.
fn yours_now(h: isize) -> bool {
    [foreground::get(), h]
        .into_iter()
        .any(|w| w != 0 && teko_core::command::protected_title(&foreground::title(w)))
}

const YOURS: &str =
    "This window is yours: I don't type or press keys in it. Carry on there yourself.";

/// What one look at the window found: the window, its title, its rectangle (x, y, w, h), the
/// controls the AI may name, and the AI's reply.
type Looked = (
    isize,
    String,
    Option<(i32, i32, i32, i32)>,
    Vec<Element>,
    Reply,
);

/// Show me: reads window `h` and asks the AI for the next steps (names only, no picture).
fn look(
    h: isize,
    cfg: &teko_ai::ProviderConfig,
    goal: &str,
    lang: &str,
    shown: &[String],
) -> Result<Looked, String> {
    let seen = read_window(h, false);
    let prompt = guide::prompt(goal, lang, &seen.title, shown, &seen.els);
    let mut steps = Vec::new();
    let done = ask(cfg, &prompt, &seen.els, None, false, false, &mut |st| {
        steps.push(st)
    })?;
    Ok((
        seen.h,
        seen.title,
        seen.frame,
        seen.els,
        Reply { done, steps },
    ))
}

/// One read of a window: its controls and, in Do it for me, its picture.
struct Seen {
    h: isize,
    title: String,
    frame: Option<(i32, i32, i32, i32)>,
    els: Vec<Element>,
    pic: Option<Vec<u8>>,
}

/// Reads window `h`: the controls in view and (`doing`) a picture, taken at the same time.
fn read_window(h: isize, doing: bool) -> Seen {
    let ahead = PREFETCH
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .take()
        .filter(|(w, at, nodes, p)| {
            let fresh = if p.is_some() { FRESH } else { FRESH_ASK };
            *w == h && at.elapsed() < fresh && !nodes.is_empty() && (p.is_some() || !doing)
        });
    let (nodes, pic) = match ahead {
        Some((_, _, nodes, pic)) => (nodes, pic.filter(|_| doing)),
        None => {
            let read = Instant::now();
            // The picture and the controls each take a few hundred ms: both at once.
            let shot = doing.then(|| {
                std::thread::spawn(move || {
                    foreground::bounds(h).and_then(|(x, y, w, hh)| picture(x, y, w, hh))
                })
            });
            let nodes = uia::snapshot_visible(h, NODES).unwrap_or_else(|e| {
                log(&format!("guide: could not read the window: {e}"));
                Vec::new()
            });
            let pic = shot.and_then(|t| t.join().ok().flatten()).or_else(|| {
                doing
                    .then(|| nodes.first())
                    .flatten()
                    .and_then(|n| picture(n.rect.x, n.rect.y, n.rect.w, n.rect.h))
            });
            log(&format!(
                "guide: read took {} ms ({} controls, picture {} KB)",
                read.elapsed().as_millis(),
                nodes.len(),
                pic.as_ref().map_or(0, |p| p.len() / 1024)
            ));
            (nodes, pic)
        }
    };
    let title = nodes.first().map(|n| n.name.clone()).unwrap_or_default();
    let frame = nodes
        .first()
        .filter(|n| n.rect.w > 0 && n.rect.h > 0)
        .map(|n| (n.rect.x, n.rect.y, n.rect.w, n.rect.h));
    let raw: Vec<Raw> = nodes
        .iter()
        .map(|n| Raw {
            name: n.name.clone(),
            kind: n.control_type.to_string(),
            x: n.rect.x,
            y: n.rect.y,
            w: n.rect.w,
            h: n.rect.h,
            password: n.is_password,
            enabled: n.is_enabled,
            offscreen: n.is_offscreen,
        })
        .collect();
    let els = guide::select_in(&raw, frame);
    Seen {
        h,
        title,
        frame,
        els,
        pic,
    }
}

/// What a Do it for me look sends while it runs: the read, each step as soon as the AI has
/// written it, then the end (done or not, or what went wrong).
enum Msg {
    Seen(Arc<Seen>),
    Step(Step),
    End(Result<bool, String>),
}

/// One running look of Do it for me, read by the drive loop.
struct Feed {
    rx: mpsc::Receiver<Msg>,
    /// Messages taken off the channel early (while a tour stop waits), in order.
    buf: VecDeque<Msg>,
    /// Every step received so far, in order.
    planned: Vec<Step>,
    /// The reply has ended: whether the goal is reached.
    ended: Option<bool>,
    /// Steps handed to the drive loop.
    popped: usize,
}

impl Feed {
    /// Starts a look in its own thread: reads window `h` (or reuses `seen`, when the screen has
    /// not changed), then asks the AI and streams its steps. `free`: an Ask (Free) look.
    #[allow(clippy::too_many_arguments)]
    fn start(
        seen: Option<Arc<Seen>>,
        h: isize,
        cfg: &teko_ai::ProviderConfig,
        goal: &str,
        lang: &str,
        shown: Vec<String>,
        stuck: Option<String>,
        free: bool,
    ) -> Self {
        let (tx, rx) = mpsc::channel();
        let (cfg, goal, lang) = (cfg.clone(), goal.to_string(), lang.to_string());
        std::thread::spawn(move || {
            let seen = seen.unwrap_or_else(|| {
                let s = read_window(h, !free);
                // Free: a window with next to no named controls (a game, a canvas, a picture)
                // can only be seen in a picture.
                Arc::new(if free && s.els.len() < 3 {
                    read_window(h, true)
                } else {
                    s
                })
            });
            let _ = tx.send(Msg::Seen(seen.clone()));
            let prompt = guide::prompt_do(
                &goal,
                &lang,
                &seen.title,
                &shown,
                stuck.as_deref(),
                &seen.els,
            );
            let end = ask(
                &cfg,
                &prompt,
                &seen.els,
                seen.pic.clone(),
                true,
                free,
                &mut |st| {
                    let _ = tx.send(Msg::Step(st));
                },
            );
            let _ = tx.send(Msg::End(end));
        });
        Self {
            rx,
            buf: VecDeque::new(),
            planned: Vec::new(),
            ended: None,
            popped: 0,
        }
    }

    /// Steps already known (planned by an earlier look), on a fresh read of the screen.
    fn ready(seen: Arc<Seen>, steps: Vec<Step>) -> Self {
        let (tx, rx) = mpsc::channel();
        let _ = tx.send(Msg::Seen(seen));
        for st in steps {
            let _ = tx.send(Msg::Step(st));
        }
        let _ = tx.send(Msg::End(Ok(false)));
        Self {
            rx,
            buf: VecDeque::new(),
            planned: Vec::new(),
            ended: None,
            popped: 0,
        }
    }

    fn note(&mut self, m: Msg) {
        match &m {
            Msg::Step(st) => self.planned.push(st.clone()),
            Msg::End(Ok(done)) => self.ended = Some(*done),
            _ => {}
        }
        self.buf.push_back(m);
    }

    /// Takes what has arrived without waiting.
    fn pump(&mut self) {
        while let Ok(m) = self.rx.try_recv() {
            self.note(m);
        }
    }
}

/// Asks the AI for the next steps, one more try when the answer cannot be read. Do it for me
/// (`doing`) hands each step to `on_step` as soon as it is written; Show me after the whole
/// reply. Returns whether the goal is reached.
fn ask(
    cfg: &teko_ai::ProviderConfig,
    prompt: &str,
    els: &[Element],
    pic: Option<Vec<u8>>,
    doing: bool,
    free: bool,
    on_step: &mut dyn FnMut(Step),
) -> Result<bool, String> {
    let system = if free {
        guide::SYSTEM_FREE
    } else if doing {
        guide::SYSTEM_DO
    } else {
        guide::SYSTEM
    };
    let mut req = ai_request(system.to_string(), prompt.to_string());
    if let (Some(png), Some(m)) = (pic, req.messages.last_mut()) {
        m.content.push(Part::Image {
            mime: "image/png".into(),
            data_b64: crate::chat::base64(&png),
        });
    }
    let started = Instant::now();
    for attempt in 0..2 {
        let token = CancellationToken::new();
        let (mut so_far, mut stream, mut first) =
            (String::new(), guide::StepStream::new(free), None);
        let text = tauri::async_runtime::block_on(stream_resilient(cfg, &req, &token, |delta| {
            if !doing {
                return;
            }
            so_far.push_str(delta);
            for st in stream.feed(&so_far, els) {
                first.get_or_insert_with(|| started.elapsed().as_millis());
                on_step(st);
            }
        }))
        .map(|a| a.text)
        .map_err(|e| {
            log(&format!("guide: AI failed: {e:?}"));
            "I couldn't reach the AI. Check your key and connection.".to_string()
        })?;
        let sent = stream.taken();
        let read = if free {
            guide::parse_free(&text, els)
        } else if doing {
            guide::parse_do(&text, els)
        } else {
            guide::parse(&text, els)
        };
        match read {
            Ok(r) => {
                let n = r.steps.len();
                // Anything the stream could not hand out early still runs, in order.
                r.steps.into_iter().skip(sent).for_each(&mut *on_step);
                log(&format!(
                    "guide: look took {} ms ({n} steps, first after {} ms)",
                    started.elapsed().as_millis(),
                    first.map_or("-".to_string(), |f: u128| f.to_string())
                ));
                return Ok(r.done);
            }
            Err(_) if sent > 0 => {
                log(&format!("guide: AI stopped early after {sent} steps"));
                return Ok(false);
            }
            Err(e) => log(&format!(
                "guide: could not read the steps (try {}): {}",
                attempt + 1,
                match e {
                    ParseError::NotJson => "not json",
                    ParseError::NoSteps => "no steps",
                }
            )),
        }
    }
    Err("I couldn't work out the steps. Try asking in other words.".into())
}

enum Wait {
    /// The person clicked.
    Next,
    /// The time given ran out (a step to read, or the pause before Teko presses).
    Due,
    Stop,
    TimedOut,
    Superseded,
}

/// Ask (Free): waits until what Teko just did shows, so the next look sees it: a new window or
/// title in front (up to 4 s after opening something, 400 ms after a click or key), then a
/// moment for it to draw. A scroll only needs the page to stop moving.
fn settle(before: (isize, String), act: &Act) {
    if matches!(act, Act::Look) {
        return;
    }
    if matches!(act, Act::Scroll(_)) {
        return std::thread::sleep(Duration::from_millis(120));
    }
    let wait = Duration::from_millis(if matches!(act, Act::Open(_)) {
        4000
    } else {
        400
    });
    let start = Instant::now();
    while start.elapsed() < wait {
        let f = foreground::get();
        if f != before.0 || foreground::title(f) != before.1 {
            return std::thread::sleep(Duration::from_millis(200));
        }
        std::thread::sleep(Duration::from_millis(25));
    }
}

/// Who presses the control of one step.
#[derive(Clone, Copy, PartialEq, Eq)]
enum By {
    /// The person; Teko only points (Show me).
    Person,
    /// The person, in Do it for me: something Teko may not do (a bank or sign-in window).
    Yours,
}

/// Puts the overlay over the whole screen that holds `at`: the window, its origin, size and scale.
fn cover(
    app: &AppHandle,
    at: (i32, i32),
) -> Option<(WebviewWindow, PhysicalPosition<i32>, PhysicalSize<u32>, f64)> {
    let mon = app
        .monitor_from_point(f64::from(at.0), f64::from(at.1))
        .ok()
        .flatten()
        .or_else(|| app.primary_monitor().ok().flatten())?;
    let (origin, size) = (*mon.position(), *mon.size());
    let Ok(win) = overlay(app) else {
        log("guide: could not build the overlay");
        return None;
    };
    let _ = win.set_position(PhysicalPosition::new(origin.x, origin.y));
    let _ = win.set_size(PhysicalSize::new(size.width, size.height));
    Some((win, origin, size, mon.scale_factor()))
}

/// The choice screen: Show me or Do it for me. The overlay takes clicks only while it is up;
/// 1, 2 and Esc work too. "Always do this" saves the pick as the `guide_mode` setting.
fn choose(app: &AppHandle, id: u64, goal: &str) -> Result<Mode, End> {
    let at = input::cursor_pos().unwrap_or((0, 0));
    let Some((win, origin, size, scale)) = cover(app, at) else {
        return Err(End::Stopped);
    };
    *PICK.lock().unwrap_or_else(|e| e.into_inner()) = None;
    ALWAYS.store(false, SeqCst);
    let _ = win.set_ignore_cursor_events(false);
    let _ = win.show();
    emit(app, "guide://choose", json!({"goal": goal}));
    // Pebble sits above the question, centred; the page lays the cards out around the middle.
    let cx = origin.x + size.width as i32 / 2;
    let cy = origin.y + size.height as i32 / 2;
    pebble::fly(
        app,
        Some((cx - PEBBLE / 2, cy - (150.0 * scale) as i32 - PEBBLE)),
    );
    let start = Instant::now();
    let mut esc = input::escape_down();
    let mut keys = [input::digit_down(1), input::digit_down(2)];
    let picked = loop {
        if !live(id) {
            break Err(End::Superseded);
        }
        if let Some(m) = PICK.lock().unwrap_or_else(|e| e.into_inner()).take() {
            break Ok(m);
        }
        let e = input::escape_down();
        if e && !esc {
            break Err(End::Stopped);
        }
        esc = e;
        let now = [input::digit_down(1), input::digit_down(2)];
        if now[0] && !keys[0] {
            break Ok(Mode::Click);
        }
        if now[1] && !keys[1] {
            break Ok(Mode::Teko);
        }
        keys = now;
        if start.elapsed() > WAIT {
            break Err(End::Notice(
                "I stopped waiting. Ask again when you are ready.".into(),
            ));
        }
        std::thread::sleep(Duration::from_millis(30));
    };
    let _ = win.set_ignore_cursor_events(true);
    let mode = picked?;
    emit(
        app,
        "guide://picked",
        json!({"mode": if mode == Mode::Teko { "teko" } else { "click" }}),
    );
    if ALWAYS.load(SeqCst) {
        remember(app, mode);
    }
    pebble::fly(app, None);
    std::thread::sleep(Duration::from_millis(650)); // the picked card's animation
    Ok(mode)
}

/// Saves the pick from the choice screen as the setting, so the question is not asked again.
fn remember(app: &AppHandle, mode: Mode) {
    let snapshot = {
        let st = app.state::<State>();
        let mut s = st.0.lock().unwrap_or_else(|e| e.into_inner());
        s.guide_mode = if mode == Mode::Teko { "teko" } else { "click" }.into();
        s.clone()
    };
    if let Err(e) = settings_file::save(&settings_file::default_path(), &snapshot) {
        log(&format!("guide: could not save the mode: {e}"));
    }
}

fn overlay(app: &AppHandle) -> tauri::Result<WebviewWindow> {
    if let Some(w) = app.get_webview_window(LABEL) {
        return Ok(w);
    }
    crate::lock::locked(WebviewWindowBuilder::new(
        app,
        LABEL,
        WebviewUrl::App("guide.html".into()),
    ))
    .title("Teko guide")
    .transparent(true)
    .decorations(false)
    .always_on_top(true)
    .skip_taskbar(true)
    .shadow(false)
    .resizable(false)
    .visible(false)
    .focusable(false)
    .inner_size(400.0, 300.0)
    .build()
}

/// Shows one step (on the screen the control is on), then waits: for the person's click on the
/// control, or, when Teko presses it, a moment to read before the press. A step without a control
/// waits for a click anywhere or enough time to read it.
#[allow(clippy::too_many_arguments)] // all of it is one step's context
fn point_at(
    app: &AppHandle,
    id: u64,
    s: &Settings,
    n: u32,
    step: &Step,
    el: Option<&Element>,
    by: By,
    frame: Option<(i32, i32, i32, i32)>,
) -> Wait {
    let cursor = input::cursor_pos();
    let anchor = el.map_or(cursor.unwrap_or((0, 0)), |e| (e.x + e.w / 2, e.y + e.h / 2));
    let Some((win, origin, size, _)) = cover(app, anchor) else {
        return Wait::Stop;
    };
    let _ = win.set_ignore_cursor_events(true);
    let _ = win.show();
    let read = Duration::from_millis((1400 + 35 * step.say.chars().count() as u64).min(4000));
    let rel = |x: i32, y: i32| json!({"x": x - origin.x, "y": y - origin.y});
    let show = |by: By| {
        emit(
            app,
            "guide://show",
            json!({
                "n": n,
                "say": step.say,
                "from": cursor.map_or(Value::Null, |(x, y)| rel(x, y)),
                "to": el.map_or(Value::Null, |e| json!({
                    "x": e.x - origin.x, "y": e.y - origin.y, "w": e.w, "h": e.h,
                })),
                "by": match by {
                    By::Person => Value::Null,
                    By::Yours => json!("yours"),
                },
                "read": read.as_millis() as u64,
                "text": guide::text_style(&s.guide_text),
                "type_ms": guide::type_ms(&step.say),
                // Do it for me: the window Teko is driving gets a glowing frame.
                "frame": frame.map_or(Value::Null, |(x, y, w, h)| json!({
                    "x": x - origin.x, "y": y - origin.y, "w": w, "h": h,
                })),
            }),
        )
    };
    show(by);
    if let Some(e) = el {
        let right = origin.x + size.width as i32;
        let bottom = origin.y + size.height as i32;
        let x = if e.x + e.w + 10 + PEBBLE <= right {
            e.x + e.w + 10
        } else {
            (e.x - 10 - PEBBLE).max(origin.x)
        };
        let y = (e.y + e.h / 2 - PEBBLE / 2).clamp(origin.y, (bottom - PEBBLE).max(origin.y));
        pebble::fly(app, Some((x, y)));
        let (at, a) = ((e.x + e.w / 2, e.y + e.h / 2), app.clone());
        std::thread::spawn(move || {
            std::thread::sleep(LANDED);
            let _ = a.run_on_main_thread(move || pebble::look(Some(at)));
        });
    }
    if s.guide_voice {
        read_aloud::narrate(app, &step.say);
    }
    let due = el
        .is_none()
        .then(|| Duration::from_millis(3500 + 45 * step.say.chars().count() as u64));
    wait(id, el, due)
}

/// Waits for a click on `el` (anywhere when there is none), Esc, a newer run, or `due`.
fn wait(id: u64, el: Option<&Element>, due: Option<Duration>) -> Wait {
    let start = Instant::now();
    let mut was_down = input::left_button_down();
    let mut esc = input::escape_down(); // an Esc already held does not count
    loop {
        if !live(id) {
            return Wait::Superseded;
        }
        let e = input::escape_down();
        if e && !esc {
            return Wait::Stop;
        }
        esc = e;
        let down = input::left_button_down();
        if down && !was_down {
            let inside = el.is_none_or(|e| {
                input::cursor_pos().is_some_and(|(x, y)| {
                    x >= e.x - SLACK
                        && x <= e.x + e.w + SLACK
                        && y >= e.y - SLACK
                        && y <= e.y + e.h + SLACK
                })
            });
            if inside {
                std::thread::sleep(Duration::from_millis(450)); // let the click take effect
                return Wait::Next;
            }
        }
        was_down = down;
        if due.is_some_and(|d| start.elapsed() > d) {
            return Wait::Due;
        }
        if start.elapsed() > WAIT {
            return Wait::TimedOut;
        }
        std::thread::sleep(Duration::from_millis(30));
    }
}
