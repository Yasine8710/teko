//! Conversation takeover, the running part. Plan:
//! knowledge/plans/2026-12-03-conversation-takeover.md. Pure rules live in `teko_core::convo`.
//!
//! A loop looks at each enabled app's hidden window every half second (`convo_web`). A chat with new
//! messages that Teko does not hold yet is NOT opened (that would mark it read): Teko asks the
//! person first, on the Knock card beside Kumo and on their phone, and the first answer wins.
//! A chat Teko holds stays open in its window: Teko reads it, asks the AI for one turn and sends
//! the reply the moment the AI has written it. The person can also type the reply themselves
//! (card or phone): Teko sends it from the hidden window, Instagram never comes up. The person writing in it themselves, Stop, 15 minutes of
//! silence, MAX_REPLIES or the AI saying it is over hand the chat back, with a word on the phone.

use crate::{log, State};
use serde::Serialize;
use serde_json::{json, Value};
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager, WebviewUrl, WebviewWindowBuilder};
use teko_core::convo::{self, Button, Heard, Line, Turn};

const LABEL: &str = "convo";
/// How often the loop looks at the apps while Teko holds a chat, and while it only watches.
const TICK_HOLDING: Duration = Duration::from_millis(250);
const TICK_WATCHING: Duration = Duration::from_millis(500);
/// The AI connection is kept open this often, so a reply does not wait for a new handshake.
const KEEP_WARM: Duration = Duration::from_secs(45);
/// The card window: the Knock card (with its reply box) and the pill above it.
const CARD: (f64, f64) = (320.0, 390.0);
/// Set when there is something to send now (the person typed a reply): the loop wakes at once.
static WAKE: AtomicBool = AtomicBool::new(false);

/// A chat with new messages, as the app's chat list shows it (not opened).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Unread {
    pub key: String,
    pub name: String,
    pub preview: String,
    /// A group chat (#151): Teko answers it only when the person was mentioned or replied to.
    pub group: bool,
    pub mentioned: bool,
}

/// One chat app's page, as the engine needs it. `convo_web` pages in the app; a fake in tests.
pub trait Page {
    fn signed_in(&self) -> Result<bool, String>;
    fn unread(&self) -> Result<Vec<Unread>, String>;
    /// Every chat the app lists now (read or not), for "handle my chat with Sara".
    fn chats(&self) -> Result<Vec<Unread>, String>;
    /// The chat open now (its key), if any.
    fn current(&self) -> Result<Option<String>, String>;
    fn open(&self, key: &str) -> Result<bool, String>;
    /// The open chat's last messages, oldest first.
    fn lines(&self) -> Result<Vec<Line>, String>;
    fn send(&self, words: &str) -> Result<(), String>;
    /// A voice note or photo of the open chat, by its line `id` (#150).
    fn media(&self, _id: &str) -> Result<Option<Media>, String> {
        Ok(None)
    }
    /// Back to the chat list: a chat left open shows no "unread", so new messages in it would
    /// be read without anyone noticing.
    fn home(&self) -> Result<(), String>;
}

/// A voice note (WAV) or photo (JPEG) read from the page, base64.
pub struct Media {
    pub kind: String,
    pub mime: String,
    pub b64: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    /// Someone wrote first: waiting for the person's yes.
    Asking,
    /// Teko holds the chat.
    Active,
    /// Teko asked the person something (money, a meeting...) and waits for their words.
    NeedsYou,
    /// The person typed the reply to a chat Teko does not hold: send it, then let go.
    Once,
}

#[derive(Clone, Debug)]
struct Held {
    id: u64,
    app: &'static str,
    key: String,
    name: String,
    phase: Phase,
    /// The first message (Asking) or Teko's question (NeedsYou), for the card.
    first: String,
    ask: Option<String>,
    goal: String,
    /// Everything Teko sent in this chat.
    sent: Vec<String>,
    /// The phone message about this chat that a typed answer points back to.
    tg_msg: i64,
    /// The person's words from the phone, to send as they are.
    pending: Option<String>,
    /// Teko's reply waiting for the person's Send (draft mode, #145).
    draft: Option<String>,
    /// What Teko heard in voice notes and saw in photos, by line id (#150); None: it couldn't.
    heard: Vec<(String, Option<String>)>,
    /// A group chat taken for one mention (#151): Teko lets go after its answer.
    group: bool,
    /// When the chat last changed, for SILENCE_DONE_S.
    moved: Instant,
    /// The lines seen last time, so the AI is asked only when something new came.
    seen: Vec<Line>,
}

#[derive(Default)]
struct Engine {
    held: Vec<Held>,
    next: u64,
    /// Chats the person said they answer themselves, until they stop showing as unread.
    declined: Vec<(&'static str, String)>,
    /// Chats the person gave to Teko: their next messages are answered without a new knock,
    /// until the person stops Teko or writes in the chat themselves.
    allowed: Vec<(&'static str, String)>,
    /// Conversations Teko finished today, one line each, for the daily digest (#123).
    /// shortcut: kept in memory, so a restart before the digest time drops them; persist if missed.
    done_today: Vec<String>,
    /// When Teko sent each message in the last hour, per app (#143).
    sent_at: Vec<(&'static str, u64)>,
}

static ENGINE: Mutex<Engine> = Mutex::new(Engine {
    held: Vec::new(),
    next: 0,
    declined: Vec::new(),
    allowed: Vec::new(),
    done_today: Vec::new(),
    sent_at: Vec::new(),
});
static RUNNING: AtomicBool = AtomicBool::new(false);

fn engine() -> std::sync::MutexGuard<'static, Engine> {
    ENGINE.lock().unwrap_or_else(|e| e.into_inner())
}

fn settings(app: &AppHandle) -> teko_core::settings::Settings {
    app.state::<State>()
        .0
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
}

fn app_name(id: &str) -> &'static str {
    convo::app(id).map_or("the app", |a| a.name)
}

// ---------------------------------------------------------------- one chat's turn (testable)

/// What one look at a held chat ended in.
#[derive(Debug, PartialEq, Eq)]
enum Outcome {
    /// Nothing to do, or a reply was sent.
    Going,
    /// The person wrote in the chat themselves.
    HandedBack,
    /// The conversation is over; the summary for the phone.
    Done(String),
    /// Teko needs the person's word; the question.
    NeedsYou(String),
    /// The person's own reply went out; Teko lets go without a word.
    Quiet,
    /// Draft mode: Teko's reply, not sent, for the person to Send or change (#145).
    Draft(String),
}

/// The AI for one turn: system, transcript, and `on_reply`, called once with the reply the
/// moment it is written (before the rest of the answer). Returns the whole turn.
type Think<'a> = dyn FnMut(&str, &str, &mut dyn FnMut(&str)) -> Option<Turn> + 'a;

/// One turn of a held chat whose window shows it: read, and when something new came, ask the
/// AI and send its reply as soon as it is written. `alive`: false once the chat was stopped.
fn turn(
    h: &mut Held,
    page: &dyn Page,
    s: &teko_core::settings::Settings,
    think: &mut Think,
    alive: &dyn Fn() -> bool,
) -> Result<Outcome, String> {
    let lines = page.lines()?;
    if convo::person_wrote(&lines, &h.sent) {
        return Ok(Outcome::HandedBack);
    }
    if let Some(words) = h.pending.take() {
        page.send(&words)?;
        log("convo: sent the person's own words");
        if h.phase == Phase::Once {
            return Ok(Outcome::Quiet);
        }
        h.sent.push(words);
        h.phase = Phase::Active;
        h.moved = Instant::now();
        h.seen = page.lines()?;
        return Ok(Outcome::Going);
    }
    if lines == h.seen || h.phase == Phase::NeedsYou {
        return Ok(
            if h.moved.elapsed().as_secs() > convo::SILENCE_DONE_S && h.phase == Phase::Active {
                Outcome::Done(format!("{} went quiet.", h.name))
            } else {
                Outcome::Going
            },
        );
    }
    h.seen = lines.clone();
    h.moved = Instant::now();
    // Voice notes and photos read as what Teko heard or saw in them (#150).
    let lines: Vec<Line> = lines
        .into_iter()
        .map(|l| match &l.media {
            Some(kind) => Line {
                words: convo::media_words(
                    kind,
                    &l.words,
                    h.heard
                        .iter()
                        .find(|(id, _)| *id == l.id)
                        .and_then(|(_, t)| t.as_deref()),
                ),
                ..l
            },
            None => l,
        })
        .collect();
    let seen_at = Instant::now();
    let waiting = convo::unanswered(&lines);
    if waiting.is_empty() {
        return Ok(Outcome::Going); // the last word is ours
    }
    if h.sent.len() >= convo::MAX_REPLIES {
        return Ok(Outcome::Done(format!(
            "I stopped after {} messages with {}.",
            h.sent.len(),
            h.name
        )));
    }
    let first = h.sent.is_empty();
    let draft = convo::drafts(s.convo_draft, &s.convo_draft_for, h.app, &h.name);
    let (mut early, mut failed): (Option<String>, Option<String>) = (None, None);
    let mut send_now = |reply: &str| {
        if early.is_some() || failed.is_some() || !alive() {
            return;
        }
        let words = convo::with_note(reply, first, s.convo_note, &s.convo_note_text);
        if draft {
            early = Some(words); // kept for the person's Send
            return;
        }
        match page.send(&words) {
            Ok(()) => {
                log(&format!(
                    "convo: sent {} ms after seeing it",
                    seen_at.elapsed().as_millis()
                ));
                early = Some(words);
            }
            Err(e) => failed = Some(e),
        }
    };
    let t = think(
        &convo::system(
            convo::style_for(&s.convo_style, &s.convo_person_styles, h.app, &h.name),
            &h.goal,
        ),
        &convo::transcript(&h.name, &lines),
        &mut send_now,
    );
    // The stream missed it (a reply split oddly): send it now from the whole answer
    // (send_now does nothing when it already went out).
    if let Some(reply) = t.as_ref().and_then(|t| t.reply.clone()) {
        send_now(&reply);
    }
    if let Some(e) = failed {
        return Err(e);
    }
    let Some(t) = t else {
        return Ok(Outcome::NeedsYou(format!(
            "I couldn't work out what to say to {}.",
            h.name
        )));
    };
    if let Some(words) = early {
        if draft {
            return Ok(Outcome::Draft(words));
        }
        h.sent.push(words);
        h.seen = page.lines().unwrap_or(lines);
    }
    if let Some(q) = t.ask_person {
        return Ok(Outcome::NeedsYou(q));
    }
    if t.done {
        return Ok(Outcome::Done(t.summary.unwrap_or_else(|| {
            format!("The conversation with {} is over.", h.name)
        })));
    }
    Ok(Outcome::Going)
}

// ---------------------------------------------------------------- handing a chat over

/// Hands one chat to Teko (voice command `take_over`, or Ask through it). The feature and the
/// app must be on and signed in; `contact` is matched against the chats the app lists. Returns
/// what to tell the person, or why it could not.
pub fn take_over(app: &AppHandle, id: &str, contact: &str, goal: &str) -> Result<String, String> {
    let s = settings(app);
    let a = convo::app(id).ok_or("Teko can't talk in that app.")?;
    if !s.convo_enabled {
        return Err("Conversations are off. Turn them on in Settings > Conversations.".into());
    }
    if !s.convo_apps.iter().any(|x| x == a.id) {
        return Err(format!(
            "{} is off for Teko. Turn it on in Settings > Conversations.",
            a.name
        ));
    }
    start(app);
    let page = crate::convo_web::WebPage { app, id: a.id };
    if !page.signed_in()? {
        return Err(format!(
            "Sign in to {} first, in Settings > Conversations.",
            a.name
        ));
    }
    let chats = page.chats()?;
    let (hid, name) = hold_named(&mut engine(), a.id, &chats, contact, goal)?;
    log(&format!("convo: a chat on {} was handed to Teko", a.id));
    WAKE.store(true, SeqCst);
    show_pill(app);
    let said = format!("Teko is talking with {name} on {}.", a.name);
    phone(app, said.clone(), hid);
    Ok(said)
}

/// "What did I miss": the unread chats of every app that is on and signed in, read from each
/// chat list (no chat is opened, so nothing is marked read), summed up by the AI; the list as it
/// is without one. Goes to the phone too when it is linked.
pub fn catch_up(app: &AppHandle) -> Result<String, String> {
    let s = settings(app);
    if !s.convo_enabled || s.convo_apps.is_empty() {
        return Err("Turn on Conversations in Settings first, so Teko can see your chats.".into());
    }
    start(app);
    let pages: Vec<_> = s
        .convo_apps
        .iter()
        .filter_map(|id| convo::app(id))
        .map(|a| (a.name, crate::convo_web::WebPage { app, id: a.id }))
        .collect();
    let Some(missed) = gather(pages.iter().map(|(n, p)| (*n, p as &dyn Page))) else {
        return Err(
            "Your chat apps are still opening or signed out. Ask again in a few seconds.".into(),
        );
    };
    if missed.is_empty() {
        return Ok(convo::catch_up_plain(&missed));
    }
    log(&format!("convo: catch-up over {} chats", missed.len()));
    let summary = crate::bubble::ai_config(&s)
        .ok()
        .and_then(|cfg| {
            let req = crate::bubble::ai_request(
                convo::CATCH_UP_SYSTEM.to_string(),
                convo::catch_up_list(&missed),
            );
            let token = teko_ai::CancellationToken::new();
            tauri::async_runtime::block_on(teko_ai::stream_resilient(&cfg, &req, &token, |_| {}))
                .map_err(|e| log(&format!("convo: catch-up ai error: {e:?}")))
                .ok()
        })
        .map(|a| a.text.trim().to_string())
        .filter(|t| !t.is_empty())
        .unwrap_or_else(|| convo::catch_up_plain(&missed));
    phone(app, summary.clone(), 0);
    Ok(summary)
}

/// The unread chats of each signed-in page; a page that fails or is signed out is skipped.
/// None when no page could be read at all (still loading, or every app signed out).
fn gather<'a>(
    pages: impl Iterator<Item = (&'static str, &'a dyn Page)>,
) -> Option<Vec<convo::Missed>> {
    let (mut out, mut read) = (Vec::new(), false);
    for (name, page) in pages {
        if !page.signed_in().unwrap_or(false) {
            continue;
        }
        match page.unread() {
            Ok(u) => out.extend(u.into_iter().map(|u| convo::Missed {
                app: name,
                name: u.name,
                preview: u.preview,
            })),
            Err(e) => {
                log(&format!("convo: catch-up skipped {name}: {e}"));
                continue;
            }
        }
        read = true;
    }
    read.then_some(out)
}

/// Picks the chat `contact` means and holds it (Active, given: its next messages are answered
/// without a knock). Returns the held id and the chat's name.
fn hold_named(
    e: &mut Engine,
    id: &'static str,
    chats: &[Unread],
    contact: &str,
    goal: &str,
) -> Result<(u64, String), String> {
    let names: Vec<&str> = chats.iter().map(|c| c.name.as_str()).collect();
    let c = match convo::find_chat(&names, contact) {
        convo::Found::One(i) => &chats[i],
        convo::Found::Many(i) => {
            let list: Vec<&str> = i.iter().map(|&i| names[i]).collect();
            return Err(format!("Which one: {}?", list.join(", ")));
        }
        convo::Found::None => {
            return Err(format!(
                "I can't find {contact} in your {} chats. Open that chat once in the app, then ask again.",
                app_name(id)
            ))
        }
    };
    if !e.allowed.iter().any(|(a, k)| *a == id && *k == c.key) {
        e.allowed.push((id, c.key.clone()));
    }
    if let Some(h) = e.held.iter_mut().find(|h| h.app == id && h.key == c.key) {
        h.phase = Phase::Active;
        h.goal = goal.to_string();
        h.moved = Instant::now();
        return Ok((h.id, h.name.clone()));
    }
    e.next += 1;
    e.held.push(Held {
        id: e.next,
        app: id,
        key: c.key.clone(),
        name: c.name.clone(),
        phase: Phase::Active,
        first: String::new(),
        ask: None,
        goal: goal.to_string(),
        sent: Vec::new(),
        tg_msg: 0,
        pending: None,
        draft: None,
        heard: Vec::new(),
        group: false,
        moved: Instant::now(),
        seen: Vec::new(),
    });
    Ok((e.next, c.name.clone()))
}

// ---------------------------------------------------------------- the loop

/// Starts the loop once; it idles while the feature is off.
pub fn start(app: &AppHandle) {
    if RUNNING.swap(true, SeqCst) {
        return;
    }
    let app = app.clone();
    std::thread::spawn(move || {
        let mut warmed = Instant::now() - KEEP_WARM;
        loop {
            let holding = engine().held.iter().any(|h| h.phase != Phase::Asking);
            let until = Instant::now() + if holding { TICK_HOLDING } else { TICK_WATCHING };
            while Instant::now() < until && !WAKE.swap(false, SeqCst) {
                std::thread::sleep(Duration::from_millis(20));
            }
            let s = settings(&app);
            if !s.convo_enabled {
                continue;
            }
            digest_if_due(&app, &s);
            if warmed.elapsed() >= KEEP_WARM {
                crate::guide::warm(&app);
                warmed = Instant::now();
            }
            for id in &s.convo_apps {
                let Some(a) = convo::app(id) else { continue };
                let page = crate::convo_web::WebPage {
                    app: &app,
                    id: a.id,
                };
                let ok = look(&app, &s, a.id, &page)
                    .map_err(|e| log(&format!("convo: {} look failed: {e}", a.id)))
                    .is_ok();
                health(&app, a.id, ok);
            }
        }
    });
}

fn unix_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// Tells the person, at most once an hour per app, that replies wait because of the cap.
fn pace_note(app: &AppHandle, id: &'static str) {
    static SAID: Mutex<Vec<(&'static str, u64)>> = Mutex::new(Vec::new());
    let now = unix_secs();
    {
        let mut said = SAID.lock().unwrap_or_else(|e| e.into_inner());
        if said
            .iter()
            .any(|(a, t)| *a == id && now.saturating_sub(*t) < 3600)
        {
            return;
        }
        said.retain(|(a, _)| *a != id);
        said.push((id, now));
    }
    log(&format!("convo: {id} hourly cap reached"));
    phone(
        app,
        format!(
            "Teko sent {} messages on {} this hour, its limit so the account does not look automated. New replies there wait a little; answer yourself if it is urgent.",
            convo::hourly_cap(id),
            app_name(id)
        ),
        0,
    );
}

/// Tracks whether each app's page can still be read (#142); tells the person once when one
/// stops working for a minute, and again when it works.
fn health(app: &AppHandle, id: &'static str, ok: bool) {
    static HEALTH: Mutex<Vec<(&'static str, convo::Health)>> = Mutex::new(Vec::new());
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let change = {
        let mut all = HEALTH.lock().unwrap_or_else(|e| e.into_inner());
        let i = match all.iter().position(|(a, _)| *a == id) {
            Some(i) => i,
            None => {
                all.push((id, convo::Health::default()));
                all.len() - 1
            }
        };
        all[i].1.record(ok, now)
    };
    let words = match change {
        Some(convo::HealthChange::Paused) => format!(
            "{} changed and Teko can't read it any more, so Teko stopped answering there. Teko will tell you when it works again.",
            app_name(id)
        ),
        Some(convo::HealthChange::Resumed) => format!("{} works again for Teko.", app_name(id)),
        None => return,
    };
    log(&format!("convo: {id} health {change:?}"));
    use tauri_plugin_notification::NotificationExt;
    let _ = app
        .notification()
        .builder()
        .title("Teko")
        .body(&words)
        .show();
    phone(app, words, 0);
}

/// The daily digest (#123): once a day after `convo_digest_at`, what Teko said for the person.
fn digest_if_due(app: &AppHandle, s: &teko_core::settings::Settings) {
    static SENT_ON: std::sync::atomic::AtomicI64 = std::sync::atomic::AtomicI64::new(-1);
    let of_day = teko_win::control::local_seconds_of_day();
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64);
    // Local midnight, rounded so the few seconds between the two clocks do not split a day.
    let today = (now - of_day + 30) / 60;
    // Started after today's time: today counts as sent (nothing was handled yet), so the next
    // digest is tomorrow's; started before it, today's goes out at its time.
    let past = convo::digest_due(of_day, &s.convo_digest_at, today, today - 1);
    let _ = SENT_ON.compare_exchange(-1, if past { today } else { today - 1 }, SeqCst, SeqCst);
    if !convo::digest_due(of_day, &s.convo_digest_at, today, SENT_ON.load(SeqCst)) {
        return;
    }
    SENT_ON.store(today, SeqCst);
    let done = std::mem::take(&mut engine().done_today);
    if let Some(text) = convo::digest(&done) {
        log(&format!("convo: digest of {} conversations", done.len()));
        phone(app, text, 0);
    }
}

/// New knocks for `id`'s unread chats, and the knocks whose chat is no longer unread (the person
/// read or answered it in the app): those cards go away. Declined chats wait until read too.
/// `rule` gives the person's rule for a chat by its name (#123): Never declines it without a
/// knock, Always holds it at once.
fn knocks(
    e: &mut Engine,
    id: &'static str,
    unread: &[Unread],
    rule: &dyn Fn(&str, bool) -> convo::Rule,
) -> (Vec<Held>, Vec<u64>) {
    let still = |k: &str| unread.iter().any(|u| u.key == k);
    e.declined.retain(|(a, k)| *a != id || still(k));
    let gone: Vec<u64> = e
        .held
        .iter()
        .filter(|h| h.app == id && h.phase == Phase::Asking && !still(&h.key))
        .map(|h| h.id)
        .collect();
    e.held.retain(|h| !gone.contains(&h.id));
    let mut out = Vec::new();
    for u in unread {
        let known = e.held.iter().any(|h| h.app == id && h.key == u.key)
            || e.declined.iter().any(|(a, k)| *a == id && *k == u.key);
        if known {
            continue;
        }
        let r = rule(&u.name, u.group);
        if r == convo::Rule::Never {
            e.declined.push((id, u.key.clone()));
            continue;
        }
        // A group: never a knock; one answer when the person is mentioned in a group set to
        // "Always answer" (#151). Not declined, so the next mention is seen.
        if u.group && !(u.mentioned && r == convo::Rule::Always) {
            continue;
        }
        let given = r == convo::Rule::Always
            || !u.group && e.allowed.iter().any(|(a, k)| *a == id && *k == u.key);
        e.next += 1;
        let h = Held {
            id: e.next,
            app: id,
            key: u.key.clone(),
            name: u.name.clone(),
            phase: if given { Phase::Active } else { Phase::Asking },
            first: u.preview.clone(),
            ask: None,
            goal: if u.group {
                convo::GROUP_GOAL.to_string()
            } else {
                String::new()
            },
            sent: Vec::new(),
            tg_msg: 0,
            pending: None,
            draft: None,
            heard: Vec::new(),
            group: u.group,
            moved: Instant::now(),
            seen: Vec::new(),
        };
        e.held.push(h.clone());
        out.push(h);
    }
    (out, gone)
}

fn look(
    app: &AppHandle,
    s: &teko_core::settings::Settings,
    id: &'static str,
    page: &dyn Page,
) -> Result<(), String> {
    if !page.signed_in()? {
        return Ok(());
    }
    // Signed in: the window goes back off screen, out of the taskbar.
    crate::convo_web::park(app, id);
    // A signed-in account always lists chats: none means the page changed under the adapter.
    if page.chats()?.is_empty() {
        return Err("no chat list on the page".into());
    }
    let unread = page.unread()?;
    let quiet = convo::in_window(
        teko_win::control::local_seconds_of_day(),
        &s.convo_auto_from,
        &s.convo_auto_to,
    );
    // Quiet hours never open a group: only its own "Always answer" rule does.
    let rule = |name: &str, group: bool| {
        convo::rule_for(&s.convo_always, &s.convo_never, quiet && !group, id, name)
    };
    let (new, gone) = knocks(&mut engine(), id, &unread, &rule);
    for g in gone {
        log(&format!("convo: a knock on {id} was answered in the app"));
        finish(app, g, "");
    }
    for h in new {
        if h.phase == Phase::Asking {
            log(&format!("convo: someone new wrote on {id}"));
            ask_person(app, &h);
        } else {
            log(&format!("convo: Teko picks a given chat back up on {id}"));
            show_pill(app);
        }
    }
    // The chat Teko holds in this app: the one open, else one with new messages.
    let held: Vec<Held> = engine()
        .held
        .iter()
        .filter(|h| h.app == id && h.phase != Phase::Asking)
        .cloned()
        .collect();
    let open = page.current()?;
    if held.is_empty() {
        if open.is_some() {
            page.home()?;
        }
        return Ok(());
    }
    // Words to send come first; then the chat already open; then one with news.
    let Some(mut h) = held
        .iter()
        .find(|h| h.pending.is_some())
        .or_else(|| {
            held.iter()
                .find(|h| Some(&h.key) == open.as_ref() && unread.iter().all(|u| u.key != h.key))
        })
        .or_else(|| held.iter().find(|h| unread.iter().any(|u| u.key == h.key)))
        .or_else(|| held.first())
        .cloned()
    else {
        return Ok(());
    };
    if open.as_deref() != Some(h.key.as_str()) && !page.open(&h.key)? {
        return Err("the chat could not be opened".into());
    }
    let cfg = crate::bubble::ai_config(s).map_err(|_| "no AI key".to_string())?;
    // What Teko said to this person before, from the log (#148), and the person's week (#149).
    let memory = format!(
        "{}{}",
        convo::past(&log_load(), id, &h.name, unix_secs()),
        crate::calendar::for_ai()
    );
    let mut think = |system: &str, chat: &str, on_reply: &mut dyn FnMut(&str)| -> Option<Turn> {
        let req = crate::bubble::ai_request(format!("{system}{memory}"), chat.to_string());
        let token = teko_ai::CancellationToken::new();
        let (mut so_far, mut fired) = (String::new(), false);
        let a =
            tauri::async_runtime::block_on(teko_ai::stream_resilient(&cfg, &req, &token, |d| {
                so_far.push_str(d);
                if !fired {
                    if let Some(r) = convo::reply_ready(&so_far) {
                        fired = true;
                        on_reply(&r);
                    }
                }
            }))
            .map_err(|e| log(&format!("convo: ai error: {e:?}")))
            .ok()?;
        convo::read_turn(&a.text)
    };
    if s.convo_media {
        understand(app, s, page, &mut h);
    }
    let hid = h.id;
    // This turn owns the words it sends; words typed meanwhile stay queued for the next one.
    if let Some(x) = engine().held.iter_mut().find(|x| x.id == hid) {
        x.pending = None;
    }
    let mine = h.pending.clone();
    let alive = || engine().held.iter().any(|x| x.id == hid);
    // Too many messages in this app this hour: the chat waits (#143).
    let now = unix_secs();
    let full = {
        let e = engine();
        let times: Vec<u64> = e
            .sent_at
            .iter()
            .filter(|(a, _)| *a == id)
            .map(|(_, t)| *t)
            .collect();
        !convo::room(&times, now, convo::hourly_cap(id))
    };
    // The person's own words from the phone or the card always go.
    if full && mine.is_none() {
        pace_note(app, id);
        return Ok(());
    }
    let before = h.sent.len();
    let out = turn(&mut h, page, s, &mut think, &alive);
    {
        let mut e = engine();
        for _ in before..h.sent.len() {
            e.sent_at.push((id, now));
        }
        e.sent_at.retain(|(_, t)| now.saturating_sub(*t) < 3600);
    }
    // Write back what changed (the chat may have been stopped meanwhile).
    {
        let mut e = engine();
        let Some(x) = e.held.iter_mut().find(|x| x.id == hid) else {
            return out.map(|_| ());
        };
        let newer = x.pending.take();
        match &out {
            Ok(_) => *x = h.clone(),
            Err(_) => x.pending = mine, // not sent: try again next look
        }
        x.pending = newer.or(x.pending.take());
    }
    let out = out?;
    match out {
        // A group mention is answered once (#151).
        Outcome::Going if h.group && h.sent.len() > before => {
            log("convo: answered a mention in a group, Teko let go");
            finish(app, h.id, "Answered a mention in the group.");
        }
        Outcome::Going => {}
        Outcome::Quiet => finish(app, h.id, ""),
        Outcome::HandedBack => {
            log("convo: the person wrote in the chat, Teko let go");
            engine().allowed.retain(|(a, k)| *a != id || *k != h.key);
            finish(app, h.id, "You wrote in the chat yourself.");
            phone(
                app,
                format!(
                    "You wrote to {} on {} yourself, so I let go of that chat.",
                    h.name,
                    app_name(id)
                ),
                0,
            );
        }
        Outcome::Done(summary) => {
            // Still given to Teko: a new message picks the chat up again without a knock.
            log("convo: conversation over, Teko waits for the next message");
            finish(app, h.id, &summary);
            engine()
                .done_today
                .push(format!("{} ({}): {summary}", h.name, app_name(id)));
            phone(
                app,
                format!(
                    "Done with {} on {} ({} messages). {summary}",
                    h.name,
                    app_name(id),
                    h.sent.len()
                ),
                0,
            );
        }
        Outcome::NeedsYou(q) => {
            if let Some(x) = engine().held.iter_mut().find(|x| x.id == h.id) {
                x.phase = Phase::NeedsYou;
                x.ask = Some(q.clone());
            }
            let words = format!(
                "{} on {}: {q}\nReply to this message with what I should send.",
                h.name,
                app_name(id)
            );
            phone(app, words, h.id);
            let mut shown = h.clone();
            shown.ask = Some(q);
            card(app, &shown);
        }
        Outcome::Draft(words) => {
            if let Some(x) = engine().held.iter_mut().find(|x| x.id == h.id) {
                x.phase = Phase::NeedsYou;
                x.draft = Some(words.clone());
            }
            log("convo: a draft waits for the person's Send");
            let text = format!(
                "{} on {}. Teko would send:\n\u{201c}{words}\u{201d}\nTap Send, or reply to this message with your own words.",
                h.name,
                app_name(id)
            );
            phone_ask(app, h.id, text, vec![("Send", format!("send:{}", h.id))]);
            let mut shown = h.clone();
            shown.draft = Some(words);
            card(app, &shown);
        }
    }
    Ok(())
}

/// Most voice notes and photos read in one look (the newest), so a flood can't stall it.
const MEDIA_PER_LOOK: usize = 3;

/// Writes out the voice notes and describes the photos the other person sent since Teko's last
/// word, before the AI answers (#150). Each is read once; one Teko couldn't read stays marked.
fn understand(app: &AppHandle, s: &teko_core::settings::Settings, page: &dyn Page, h: &mut Held) {
    let Ok(lines) = page.lines() else {
        return;
    };
    let from = lines.iter().rposition(|l| l.mine).map_or(0, |i| i + 1);
    let todo: Vec<&Line> = lines[from..]
        .iter()
        .filter(|l| l.media.is_some() && !l.id.is_empty())
        .filter(|l| !h.heard.iter().any(|(id, _)| *id == l.id))
        .collect();
    for l in todo.iter().rev().take(MEDIA_PER_LOOK) {
        let got = page
            .media(&l.id)
            .map_err(|e| log(&format!("convo: {e}")))
            .ok()
            .flatten();
        let text = got.and_then(|m| match m.kind.as_str() {
            "voice" => {
                let wav = teko_ai::from_base64(&m.b64)?;
                tauri::async_runtime::block_on(crate::voice::transcribe(app, &wav))
                    .map_err(|e| log(&format!("convo: voice note not heard: {e}")))
                    .ok()
            }
            _ => describe(s, &m),
        });
        log(if text.is_some() {
            "convo: a voice note or photo was understood"
        } else {
            "convo: a voice note or photo was not understood"
        });
        h.heard.push((l.id.clone(), text));
    }
}

/// A short description of a photo, from the AI.
fn describe(s: &teko_core::settings::Settings, m: &Media) -> Option<String> {
    use teko_ai::{Message, Part, Role};
    let cfg = crate::bubble::ai_config(s).ok()?;
    let mut req = crate::bubble::ai_request(convo::PHOTO_SYSTEM.to_string(), String::new());
    req.messages = vec![Message {
        role: Role::User,
        content: vec![Part::Image {
            mime: m.mime.clone(),
            data_b64: m.b64.clone(),
        }],
    }];
    let token = teko_ai::CancellationToken::new();
    tauri::async_runtime::block_on(teko_ai::stream_resilient(&cfg, &req, &token, |_| {}))
        .map_err(|e| log(&format!("convo: photo not seen: {e:?}")))
        .ok()
        .map(|a| a.text.trim().to_string())
        .filter(|t| !t.is_empty())
}

/// Removes a chat from what Teko holds, logs what Teko said in it, and updates the pill.
fn finish(app: &AppHandle, id: u64, summary: &str) {
    let gone: Vec<Held> = {
        let mut e = engine();
        let (gone, keep) = std::mem::take(&mut e.held)
            .into_iter()
            .partition(|h| h.id == id);
        e.held = keep;
        gone
    };
    record(&gone, summary);
    let _ = app.emit_to(LABEL, "convo://settled", json!({"id": id}));
    pill(app);
}

// ---------------------------------------------------------------- the log (#146)

/// One writer at a time for the log file.
static LOG_FILE: Mutex<()> = Mutex::new(());

fn log_path() -> std::path::PathBuf {
    teko_core::settings::default_path().with_file_name("conversations.json")
}

fn log_load() -> Vec<convo::Handled> {
    std::fs::read_to_string(log_path())
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

fn log_save(list: &[convo::Handled]) -> Result<(), String> {
    let p = log_path();
    let tmp = p.with_extension("json.tmp");
    let text = serde_json::to_string_pretty(list).map_err(|e| e.to_string())?;
    std::fs::write(&tmp, text)
        .and_then(|_| std::fs::rename(&tmp, &p))
        .map_err(|e| format!("Teko couldn't save the conversation log: {e}"))
}

/// Writes the chats Teko let go of into the log, those where it sent something.
fn record(gone: &[Held], summary: &str) {
    let said: Vec<&Held> = gone.iter().filter(|h| !h.sent.is_empty()).collect();
    if said.is_empty() {
        return;
    }
    let _one = LOG_FILE.lock().unwrap_or_else(|e| e.into_inner());
    let mut list = log_load();
    for h in said {
        convo::log_add(
            &mut list,
            convo::Handled {
                id: 0,
                at: unix_secs(),
                app: h.app.into(),
                name: h.name.clone(),
                summary: summary.into(),
                sent: h.sent.clone(),
            },
        );
    }
    if let Err(e) = log_save(&list) {
        log(&format!("convo: {e}"));
    }
}

/// Settings > Conversations: what Teko said, newest first.
#[tauri::command]
pub fn convo_log() -> Vec<convo::Handled> {
    log_load()
}

/// Deletes one conversation from the log, or all of them (`id` None). Returns what is left.
#[tauri::command]
pub fn convo_log_delete(id: Option<u64>) -> Result<Vec<convo::Handled>, String> {
    let _one = LOG_FILE.lock().unwrap_or_else(|e| e.into_inner());
    let mut list = log_load();
    list.retain(|h| id.is_some_and(|id| h.id != id));
    log_save(&list)?;
    Ok(list)
}

/// Sends `words` to the phone; `for_chat` remembers the message so a typed answer finds it.
fn phone(app: &AppHandle, words: String, for_chat: u64) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        match crate::telegram::notify(&app, &words, &[]).await {
            Ok(m) if for_chat != 0 => {
                if let Some(h) = engine().held.iter_mut().find(|h| h.id == for_chat) {
                    h.tg_msg = m;
                }
            }
            Ok(_) => {}
            Err(_) => log("convo: phone not reached"),
        }
    });
}

/// Focus time ended: the knocks it held are shown now, if their chat is still waiting.
pub fn show_held(app: &AppHandle, ids: &[u64]) {
    let waiting: Vec<Held> = engine()
        .held
        .iter()
        .filter(|h| ids.contains(&h.id) && h.phase == Phase::Asking)
        .cloned()
        .collect();
    for h in &waiting {
        ask_person(app, h);
    }
}

/// Someone wrote first: the Knock card and the phone, with the same two answers.
fn ask_person(app: &AppHandle, h: &Held) {
    // Focus time: the card and the phone wait until it ends (#127).
    if crate::focus::hold(h.id) {
        return;
    }
    card(app, h);
    let words = format!(
        "{}: {} wrote to you.\n\u{201c}{}\u{201d}\nLet Teko reply, or reply to this message with what to send.",
        app_name(h.app),
        h.name,
        h.first
    );
    let id = h.id;
    phone_ask(
        app,
        id,
        words,
        vec![
            ("Let Teko reply", format!("yes:{id}")),
            ("I'll answer", format!("no:{id}")),
        ],
    );
}

/// A phone message about chat `id` with buttons; a typed answer to it finds the chat.
fn phone_ask(app: &AppHandle, id: u64, words: String, buttons: Vec<(&'static str, String)>) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let buttons: Vec<Button> = buttons
            .iter()
            .map(|(label, data)| Button { label, data })
            .collect();
        if let Ok(m) = crate::telegram::notify(&app, &words, &buttons).await {
            if let Some(h) = engine().held.iter_mut().find(|h| h.id == id) {
                h.tg_msg = m;
            }
        }
    });
}

#[derive(Serialize)]
struct Ask<'a> {
    id: u64,
    app: &'a str,
    name: &'a str,
    first: &'a str,
    ask: Option<&'a str>,
    draft: Option<&'a str>,
}

/// Shows the card window above Kumo with `h`'s request. Off the WebView2 callback.
fn card(app: &AppHandle, h: &Held) {
    let payload = Ask {
        id: h.id,
        app: h.app,
        name: &h.name,
        first: &h.first,
        ask: h.ask.as_deref(),
        draft: h.draft.as_deref(),
    };
    let app2 = app.clone();
    let v = serde_json::to_value(&payload).unwrap_or(Value::Null);
    crate::lock::off_callback(move || show_window(&app2, Some(v)));
}

/// Shows the card window with only the pill, for a chat Teko picked back up on its own.
fn show_pill(app: &AppHandle) {
    let app2 = app.clone();
    crate::lock::off_callback(move || show_window(&app2, None));
}

/// The card window on screen, with a request (`ask`) or just the pill. Never on a WebView2
/// callback: it may build the window.
fn show_window(app: &AppHandle, ask: Option<Value>) {
    static ONE: Mutex<()> = Mutex::new(());
    // Two knocks in one look built two windows; the stray one kept a dead card on screen.
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let w = match app.get_webview_window(LABEL) {
        Some(w) => w,
        None => match crate::lock::locked(WebviewWindowBuilder::new(
            app,
            LABEL,
            WebviewUrl::App("convo.html".into()),
        ))
        .title("Teko conversations")
        .transparent(true)
        .decorations(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .shadow(false)
        .resizable(false)
        .focusable(false) // never takes the keyboard from a video or a game (see convo_focus)
        .visible(false)
        .inner_size(CARD.0, CARD.1)
        .build()
        {
            Ok(w) => w,
            Err(e) => return log(&format!("convo: card window failed: {e}")),
        },
    };
    place(app, &w);
    let _ = w.show();
    match ask {
        Some(v) => {
            let _ = app.emit_to(LABEL, "convo://ask", v);
            crate::sfx::play(app, teko_core::sfx::Sfx::YourTurn);
        }
        None => pill(app),
    }
}

/// Puts the card window just above Kumo (or the bottom-right corner without Kumo).
fn place(app: &AppHandle, w: &tauri::WebviewWindow) {
    let scale = w.scale_factor().unwrap_or(1.0);
    let (cw, ch) = ((CARD.0 * scale) as i32, (CARD.1 * scale) as i32);
    let k = crate::pebble::rect_off_main(app);
    let (cx, cy) = k.map_or((i32::MAX / 2, i32::MAX / 2), |r| {
        ((r.left + r.right) / 2, (r.top + r.bottom) / 2)
    });
    let work = teko_pebble::window::work_area_at(cx.min(1 << 20), cy.min(1 << 20));
    let (x, y) = match k {
        Some(r) => (r.right - cw, r.top - ch),
        None => (work.right - cw - 16, work.bottom - ch - 16),
    };
    let x = x.clamp(work.left, (work.right - cw).max(work.left));
    let y = y.clamp(work.top, (work.bottom - ch).max(work.top));
    let _ = w.set_position(tauri::PhysicalPosition::new(x, y));
}

#[derive(Serialize)]
struct Active {
    name: String,
}

fn active() -> Vec<Active> {
    engine()
        .held
        .iter()
        .filter(|h| !matches!(h.phase, Phase::Asking | Phase::Once))
        .map(|h| Active {
            name: h.name.clone(),
        })
        .collect()
}

fn pill(app: &AppHandle) {
    let list = active();
    let _ = app.emit_to(LABEL, "convo://pill", &list);
    if list.is_empty() && !engine().held.iter().any(|h| h.phase == Phase::Asking) {
        if let Some(w) = app.get_webview_window(LABEL) {
            let _ = w.hide();
        }
    }
}

/// The person's answer to a Knock card or a phone button. The first answer wins.
fn settle(app: &AppHandle, id: u64, yes: bool) {
    let mut e = engine();
    let Some(i) = e
        .held
        .iter()
        .position(|h| h.id == id && h.phase == Phase::Asking)
    else {
        return; // already answered elsewhere
    };
    if yes {
        e.held[i].phase = Phase::Active;
        e.held[i].moved = Instant::now();
        let given = (e.held[i].app, e.held[i].key.clone());
        if !e.allowed.contains(&given) {
            e.allowed.push(given);
        }
        log("convo: the person let Teko reply");
    } else {
        let h = e.held.remove(i);
        e.declined.push((h.app, h.key));
        log("convo: the person answers themselves");
    }
    drop(e);
    let _ = app.emit_to(LABEL, "convo://settled", json!({"id": id}));
    pill(app);
}

#[tauri::command]
pub fn convo_answer(app: AppHandle, id: u64, yes: bool) {
    settle(&app, id, yes);
}

/// The person's own reply to a chat (typed on the card or the phone): Teko sends it as it is
/// from the hidden window, at once. A chat Teko does not hold is let go right after.
fn reply_with(app: &AppHandle, id: u64, words: &str) -> bool {
    let words = words.trim();
    if words.is_empty() {
        return false;
    }
    let mut e = engine();
    let Some(h) = e.held.iter_mut().find(|h| h.id == id) else {
        return false;
    };
    if h.phase == Phase::Asking {
        h.phase = Phase::Once;
    }
    h.pending = Some(words.chars().take(1000).collect());
    h.ask = None;
    h.draft = None;
    drop(e);
    WAKE.store(true, SeqCst);
    let _ = app.emit_to(LABEL, "convo://settled", json!({"id": id}));
    true
}

/// The card takes the keyboard only while the person types a reply in it.
#[tauri::command]
pub fn convo_focus(app: AppHandle, on: bool) {
    crate::lock::off_callback(move || {
        if let Some(w) = app.get_webview_window(LABEL) {
            let _ = w.set_focusable(on);
            if on {
                let _ = w.set_focus();
            }
        }
    });
}

#[tauri::command]
pub fn convo_reply(app: AppHandle, id: u64, words: String) -> Result<(), String> {
    if reply_with(&app, id, &words) {
        Ok(())
    } else {
        Err("That message is gone.".into())
    }
}

#[derive(Serialize)]
pub struct Scene {
    ask: Option<Value>,
    active: Vec<Active>,
}

/// What the card shows when its page loads late.
#[tauri::command]
pub fn convo_scene() -> Scene {
    let ask = engine()
        .held
        .iter()
        .find(|h| {
            h.phase == Phase::Asking
                || (h.ask.is_some() || h.draft.is_some()) && h.phase == Phase::NeedsYou
        })
        .map(|h| json!({"id": h.id, "app": h.app, "name": h.name, "first": h.first, "ask": h.ask, "draft": h.draft}));
    Scene {
        ask,
        active: active(),
    }
}

/// The pill's Stop: Teko lets go of every chat at once.
#[tauri::command]
pub fn convo_stop_all(app: AppHandle) {
    stop_all(&app);
}

/// Stops every chat Teko holds (the pill's Stop, or /stop from the phone). Returns how many.
fn stop_all(app: &AppHandle) -> usize {
    let stopped: Vec<Held> = {
        let mut e = engine();
        let (stopped, keep) = std::mem::take(&mut e.held)
            .into_iter()
            .partition(|h| h.phase != Phase::Asking);
        e.held = keep;
        e.allowed.clear(); // Stop means stop: the next message knocks again
        stopped
    };
    let n = stopped.len();
    record(&stopped, "You stopped Teko.");
    log(&format!("convo: stopped {n} chats"));
    pill(app);
    n
}

/// Something the person did on their phone: a Knock button, or words that answer one of Teko's
/// questions (sent into that chat as they are).
pub fn heard(app: &AppHandle, h: Heard) {
    match h {
        Heard::Button { data, .. } if data.starts_with("agent:") => {
            crate::agent::agent_decide(data == "agent:yes");
        }
        Heard::Button { data, .. } => match data.split_once(':') {
            Some(("yes", n)) => settle(app, n.parse().unwrap_or(0), true),
            Some(("no", n)) => settle(app, n.parse().unwrap_or(0), false),
            Some(("send", n)) => {
                // The draft as Teko wrote it (#145); gone if the person already answered.
                let id = n.parse().unwrap_or(0);
                let draft = engine()
                    .held
                    .iter()
                    .find(|h| h.id == id)
                    .and_then(|h| h.draft.clone());
                if let Some(d) = draft {
                    reply_with(app, id, &d);
                }
            }
            _ => {}
        },
        Heard::Words { words, .. } if convo::is_stop(&words) => {
            let n = stop_all(app);
            phone(
                app,
                match n {
                    0 => "Teko wasn't talking in any chat.".into(),
                    1 => "Stopped. Teko let go of 1 chat.".into(),
                    n => format!("Stopped. Teko let go of {n} chats."),
                },
                0,
            );
        }
        Heard::Words {
            words, reply_to, ..
        } => {
            // A reply to one of Teko's notifications: those words go to that chat.
            let target = engine()
                .held
                .iter()
                .find(|h| h.tg_msg != 0 && reply_to == Some(h.tg_msg))
                .map(|h| h.id);
            match target {
                Some(id) => {
                    reply_with(app, id, &words);
                }
                // A new message (not a reply to an old notification) is an order for Teko (#122).
                None if reply_to.is_none() && !words.trim().is_empty() => {
                    let app = app.clone();
                    std::thread::spawn(move || crate::agent::from_phone(&app, words));
                }
                None => {}
            }
        }
        Heard::Start { .. } => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    #[derive(Default)]
    struct Fake {
        lines: RefCell<Vec<Line>>,
        sent: RefCell<Vec<String>>,
    }

    impl Page for Fake {
        fn signed_in(&self) -> Result<bool, String> {
            Ok(true)
        }
        fn unread(&self) -> Result<Vec<Unread>, String> {
            Ok(vec![])
        }
        fn chats(&self) -> Result<Vec<Unread>, String> {
            Ok(vec![])
        }
        fn current(&self) -> Result<Option<String>, String> {
            Ok(Some("sara".into()))
        }
        fn open(&self, _: &str) -> Result<bool, String> {
            Ok(true)
        }
        fn lines(&self) -> Result<Vec<Line>, String> {
            Ok(self.lines.borrow().clone())
        }
        fn home(&self) -> Result<(), String> {
            Ok(())
        }
        fn send(&self, words: &str) -> Result<(), String> {
            self.sent.borrow_mut().push(words.to_string());
            self.lines.borrow_mut().push(Line {
                media: None,
                id: String::new(),
                mine: true,
                words: words.to_string(),
            });
            Ok(())
        }
    }

    /// A chat list only: what "what did I miss" reads.
    struct Inbox(Result<bool, String>, Vec<Unread>);

    impl Page for Inbox {
        fn signed_in(&self) -> Result<bool, String> {
            self.0.clone()
        }
        fn unread(&self) -> Result<Vec<Unread>, String> {
            Ok(self.1.clone())
        }
        fn chats(&self) -> Result<Vec<Unread>, String> {
            Ok(self.1.clone())
        }
        fn current(&self) -> Result<Option<String>, String> {
            panic!("catch-up never looks at the open chat")
        }
        fn open(&self, _: &str) -> Result<bool, String> {
            panic!("catch-up never opens a chat")
        }
        fn lines(&self) -> Result<Vec<Line>, String> {
            panic!("catch-up never reads a chat")
        }
        fn send(&self, _: &str) -> Result<(), String> {
            panic!("catch-up never sends")
        }
        fn home(&self) -> Result<(), String> {
            panic!("catch-up never moves the page")
        }
    }

    #[test]
    fn catch_up_reads_only_the_chat_lists_of_signed_in_apps() {
        let u = |name: &str, preview: &str| Unread {
            key: name.into(),
            name: name.into(),
            preview: preview.into(),
            ..Default::default()
        };
        let wa = Inbox(
            Ok(true),
            vec![u("Sara", "free tonight?"), u("Mom", "call me")],
        );
        let ig = Inbox(Ok(false), vec![u("Ghost", "never read")]);
        let tg = Inbox(Err("still loading".into()), vec![]);
        let all: [(&'static str, &dyn Page); 3] =
            [("WhatsApp", &wa), ("Instagram", &ig), ("Telegram", &tg)];
        let missed = gather(all.into_iter()).unwrap();
        assert_eq!(
            missed
                .iter()
                .map(|m| (m.app, m.name.as_str()))
                .collect::<Vec<_>>(),
            [("WhatsApp", "Sara"), ("WhatsApp", "Mom")]
        );
        // Nothing could be read: not "nothing new".
        assert!(gather([("Telegram", &tg as &dyn Page)].into_iter()).is_none());
        let quiet = Inbox(Ok(true), vec![]);
        assert_eq!(
            gather([("WhatsApp", &quiet as &dyn Page)].into_iter()),
            Some(vec![])
        );
    }

    #[test]
    fn a_chat_handed_over_by_name_is_held_and_given() {
        let chat = |k: &str, n: &str| Unread {
            key: k.into(),
            name: n.into(),
            preview: String::new(),
            ..Default::default()
        };
        let chats = [
            chat("k1", "Sara Ben Ali"),
            chat("k2", "Sami"),
            chat("k3", "Samir"),
        ];
        let mut e = Engine::default();
        let (id, name) = hold_named(&mut e, "whatsapp", &chats, "sara", "say I'm late").unwrap();
        assert_eq!(name, "Sara Ben Ali");
        assert_eq!(e.held.len(), 1);
        assert_eq!(e.held[0].phase, Phase::Active);
        assert_eq!(e.held[0].goal, "say I'm late");
        assert_eq!(e.held[0].id, id);
        assert_eq!(e.allowed, vec![("whatsapp", "k1".to_string())]);
        // Asking again holds the same chat once, with the new goal.
        hold_named(&mut e, "whatsapp", &chats, "Sara Ben Ali", "").unwrap();
        assert_eq!((e.held.len(), e.allowed.len()), (1, 1));
        assert_eq!(e.held[0].goal, "");
        // A knock waiting for a yes becomes held at once.
        e.held[0].phase = Phase::Asking;
        hold_named(&mut e, "whatsapp", &chats, "sara", "").unwrap();
        assert_eq!(e.held[0].phase, Phase::Active);
        assert_eq!(
            hold_named(&mut e, "whatsapp", &chats, "sam", ""),
            Err("Which one: Sami, Samir?".into())
        );
        assert!(hold_named(&mut e, "whatsapp", &chats, "Karim", "")
            .unwrap_err()
            .starts_with("I can't find Karim in your WhatsApp chats"));
        assert_eq!(e.held.len(), 1);
    }

    fn held() -> Held {
        Held {
            id: 1,
            app: "whatsapp",
            key: "sara".into(),
            name: "Sara".into(),
            phase: Phase::Active,
            first: String::new(),
            ask: None,
            goal: String::new(),
            sent: Vec::new(),
            tg_msg: 0,
            pending: None,
            draft: None,
            heard: Vec::new(),
            group: false,
            moved: Instant::now(),
            seen: Vec::new(),
        }
    }

    fn said(mine: bool, w: &str) -> Line {
        Line {
            mine,
            words: w.into(),
            ..Default::default()
        }
    }

    fn turn_says(reply: &str, done: bool, ask: &str) -> Option<Turn> {
        Some(Turn {
            reply: (!reply.is_empty()).then(|| reply.to_string()),
            done,
            ask_person: (!ask.is_empty()).then(|| ask.to_string()),
            summary: done.then(|| "She'll call tomorrow.".to_string()),
        })
    }

    #[test]
    fn a_group_is_answered_only_for_a_mention_and_only_when_allowed() {
        let g = |k: &str, mentioned: bool| Unread {
            key: k.into(),
            name: k.into(),
            preview: "@you are you coming?".into(),
            group: true,
            mentioned,
        };
        let rule = |n: &str, _: bool| match n {
            "Family" => convo::Rule::Always,
            _ => convo::Rule::Ask,
        };
        let mut e = Engine::default();
        let (new, _) = knocks(
            &mut e,
            "whatsapp",
            &[g("Family", false), g("Team", true)],
            &rule,
        );
        assert!(
            new.is_empty(),
            "no knock for a group, mentioned or not, unless allowed"
        );
        assert!(e.declined.is_empty(), "a later mention is still seen");
        let (new, _) = knocks(&mut e, "whatsapp", &[g("Family", true)], &rule);
        assert_eq!(new.len(), 1);
        assert_eq!(new[0].phase, Phase::Active);
        assert!(new[0].group && new[0].goal == convo::GROUP_GOAL);
        // A person's chat is untouched.
        let one = Unread {
            key: "Sara".into(),
            name: "Sara".into(),
            preview: "hi".into(),
            ..Default::default()
        };
        let (new, _) = knocks(&mut e, "whatsapp", &[one], &rule);
        assert_eq!(new[0].phase, Phase::Asking);
    }

    #[test]
    fn a_knock_goes_away_once_the_chat_is_read_in_the_app() {
        let ask = |_: &str, _: bool| convo::Rule::Ask;
        let u = |k: &str| Unread {
            key: k.into(),
            name: k.into(),
            preview: "hi".into(),
            ..Default::default()
        };
        let mut e = Engine {
            next: 10,
            ..Engine::default()
        };
        e.held.push(held()); // whatsapp "sara", held by Teko: never a knock
        let (new, gone) = knocks(&mut e, "instagram", &[u("nour"), u("sara")], &ask);
        assert_eq!((new.len(), gone.len()), (2, 0));
        let (new, gone) = knocks(&mut e, "instagram", &[u("nour"), u("sara")], &ask);
        assert!(new.is_empty() && gone.is_empty(), "one knock per chat");
        // The person answered Nour in Instagram: her card goes, Sara's stays.
        let (new, gone) = knocks(&mut e, "instagram", &[u("sara")], &ask);
        assert!(new.is_empty());
        assert_eq!(gone, [11]);
        assert!(e.held.iter().all(|h| h.key != "nour"));
        // Other apps and held chats are untouched.
        let _ = knocks(&mut e, "instagram", &[], &ask);
        assert_eq!(e.held.len(), 1);
        assert_eq!(e.held[0].app, "whatsapp");
    }

    #[test]
    fn rules_decline_or_hold_without_a_knock() {
        let u = |n: &str| Unread {
            key: n.into(),
            name: n.into(),
            preview: "hi".into(),
            ..Default::default()
        };
        let rule = |name: &str, _: bool| match name {
            "Mom" => convo::Rule::Always,
            "Karim" => convo::Rule::Never,
            _ => convo::Rule::Ask,
        };
        let mut e = Engine::default();
        let (new, _) = knocks(
            &mut e,
            "whatsapp",
            &[u("Mom"), u("Karim"), u("Lina")],
            &rule,
        );
        assert_eq!(
            new.iter()
                .map(|h| (h.name.as_str(), h.phase))
                .collect::<Vec<_>>(),
            [("Mom", Phase::Active), ("Lina", Phase::Asking)]
        );
        assert_eq!(e.declined, [("whatsapp", "Karim".to_string())]);
        // Karim stays declined while unread: still no knock.
        let (new, _) = knocks(&mut e, "whatsapp", &[u("Karim")], &rule);
        assert!(new.is_empty());
    }

    #[test]
    fn a_chat_the_person_handed_over_is_picked_back_up_without_a_knock() {
        let u = Unread {
            key: "ysn".into(),
            name: "Ysn".into(),
            preview: "aloo?".into(),
            ..Default::default()
        };
        let ask = |_: &str, _: bool| convo::Rule::Ask;
        let mut e = Engine::default();
        e.allowed.push(("whatsapp", "ysn".into()));
        let (new, gone) = knocks(&mut e, "whatsapp", std::slice::from_ref(&u), &ask);
        assert!(gone.is_empty());
        assert_eq!(new.len(), 1);
        assert_eq!(
            new[0].phase,
            Phase::Active,
            "no knock for a chat Teko was given"
        );
        assert_eq!(e.held[0].phase, Phase::Active);
        // Once held, it is not picked up twice; other apps' chats by that name still knock.
        let (new, _) = knocks(&mut e, "whatsapp", std::slice::from_ref(&u), &ask);
        assert!(new.is_empty());
        assert_eq!(e.held.len(), 1);
        let (new, _) = knocks(&mut e, "instagram", &[u], &ask);
        assert_eq!(new[0].phase, Phase::Asking);
    }

    #[test]
    fn a_new_message_gets_one_reply_with_the_note_then_teko_waits() {
        let page = Fake::default();
        page.lines
            .borrow_mut()
            .push(said(false, "hey! free tonight?"));
        let s = teko_core::settings::Settings::default();
        let (mut h, mut asked) = (held(), 0);
        let mut think = |_: &str, chat: &str, _: &mut dyn FnMut(&str)| {
            asked += 1;
            assert!(chat.contains("Sara: hey! free tonight?"));
            turn_says("yes! what's the plan?", false, "")
        };
        let out = turn(&mut h, &page, &s, &mut think, &|| true).unwrap();
        assert_eq!(out, Outcome::Going);
        assert_eq!(
            page.sent.borrow().as_slice(),
            [format!("yes! what's the plan? {}", convo::DEFAULT_NOTE)]
        );
        // Nothing new: no second AI call, nothing sent.
        let out = turn(&mut h, &page, &s, &mut think, &|| true).unwrap();
        assert_eq!(out, Outcome::Going);
        assert_eq!(asked, 1);
        page.lines.borrow_mut().push(said(false, "cinema at 9?"));
        let mut think2 = |_: &str, _: &str, _: &mut dyn FnMut(&str)| {
            turn_says("", false, "Sara asks: cinema at 9?")
        };
        let out = turn(&mut h, &page, &s, &mut think2, &|| true).unwrap();
        assert_eq!(out, Outcome::NeedsYou("Sara asks: cinema at 9?".into()));
        assert_eq!(
            page.sent.borrow().len(),
            1,
            "money, meetings: the person decides"
        );
    }

    #[test]
    fn the_persons_phone_answer_is_sent_as_is() {
        let page = Fake::default();
        page.lines.borrow_mut().push(said(false, "cinema at 9?"));
        let s = teko_core::settings::Settings::default();
        let mut h = held();
        h.phase = Phase::NeedsYou;
        h.pending = Some("yes 9 is perfect".into());
        let out = turn(&mut h, &page, &s, &mut |_, _, _| panic!("no AI"), &|| true).unwrap();
        assert_eq!(out, Outcome::Going);
        assert_eq!(page.sent.borrow().as_slice(), ["yes 9 is perfect"]);
        assert_eq!(h.phase, Phase::Active);
    }

    #[test]
    fn the_ai_reads_voice_notes_and_photos_as_what_teko_understood() {
        let page = Fake::default();
        page.lines.borrow_mut().extend([
            Line {
                media: Some("voice".into()),
                id: "7".into(),
                ..said(false, "")
            },
            Line {
                media: Some("photo".into()),
                id: "8".into(),
                ..said(false, "the new place")
            },
        ]);
        let s = teko_core::settings::Settings::default();
        let mut h = held();
        h.heard
            .push(("7".into(), Some("call me when you land".into())));
        h.heard.push(("8".into(), None));
        let mut seen = String::new();
        let mut think = |_: &str, chat: &str, _: &mut dyn FnMut(&str)| {
            seen = chat.to_string();
            None
        };
        let _ = turn(&mut h, &page, &s, &mut think, &|| true);
        assert!(
            seen.contains("[voice note] call me when you land"),
            "{seen}"
        );
        assert!(
            seen.contains("[a photo Teko could not see] the new place"),
            "{seen}"
        );
    }

    #[test]
    fn a_draft_waits_and_goes_out_on_send() {
        let page = Fake::default();
        page.lines.borrow_mut().push(said(false, "dinner at 8?"));
        let s = teko_core::settings::Settings {
            convo_note: false,
            convo_draft_for: vec![convo::rule_key("whatsapp", "Sara")],
            ..Default::default()
        };
        let mut h = held();
        let mut think = |_: &str, _: &str, on_reply: &mut dyn FnMut(&str)| {
            on_reply("sure, see you!");
            turn_says("sure, see you!", false, "")
        };
        let out = turn(&mut h, &page, &s, &mut think, &|| true).unwrap();
        assert_eq!(out, Outcome::Draft("sure, see you!".into()));
        assert!(page.sent.borrow().is_empty(), "nothing sent before Send");
        assert!(h.sent.is_empty());
        // Send (or the person's edit) comes back as pending words.
        h.phase = Phase::NeedsYou;
        h.pending = Some("sure, see you at 8!".into());
        let out = turn(&mut h, &page, &s, &mut |_, _, _| panic!("no AI"), &|| true).unwrap();
        assert_eq!(out, Outcome::Going);
        assert_eq!(page.sent.borrow().as_slice(), ["sure, see you at 8!"]);
        assert_eq!(h.phase, Phase::Active);
    }

    #[test]
    fn the_reply_goes_out_before_the_ai_finishes() {
        let page = Fake::default();
        page.lines.borrow_mut().push(said(false, "hi"));
        let s = teko_core::settings::Settings {
            convo_note: false,
            ..Default::default()
        };
        let mut h = held();
        let mut think = |_: &str, _: &str, on_reply: &mut dyn FnMut(&str)| {
            on_reply("hey!");
            assert_eq!(page.sent.borrow().as_slice(), ["hey!"], "sent mid-stream");
            turn_says("hey!", false, "")
        };
        assert_eq!(
            turn(&mut h, &page, &s, &mut think, &|| true).unwrap(),
            Outcome::Going
        );
        assert_eq!(page.sent.borrow().len(), 1, "not sent twice");
        assert_eq!(h.sent, ["hey!"]);
    }

    #[test]
    fn a_typed_reply_to_a_knock_goes_out_and_teko_lets_go() {
        let page = Fake::default();
        page.lines.borrow_mut().push(said(false, "you there?"));
        let s = teko_core::settings::Settings::default();
        let mut h = held();
        h.phase = Phase::Once;
        h.pending = Some("yes, one sec".into());
        let out = turn(&mut h, &page, &s, &mut |_, _, _| panic!("no AI"), &|| true).unwrap();
        assert_eq!(out, Outcome::Quiet);
        assert_eq!(
            page.sent.borrow().as_slice(),
            ["yes, one sec"],
            "no note on the person's own words"
        );
    }

    #[test]
    fn the_person_writing_takes_it_back_and_goodbyes_end_it() {
        let page = Fake::default();
        page.lines.borrow_mut().push(said(false, "hi"));
        let s = teko_core::settings::Settings {
            convo_note: false,
            ..Default::default()
        };
        let mut h = held();
        turn(
            &mut h,
            &page,
            &s,
            &mut |_, _, _| turn_says("hey", false, ""),
            &|| true,
        )
        .unwrap();
        page.lines.borrow_mut().push(said(false, "ok bye!"));
        let out = turn(
            &mut h,
            &page,
            &s,
            &mut |_, _, _| turn_says("bye!", true, ""),
            &|| true,
        )
        .unwrap();
        assert_eq!(out, Outcome::Done("She'll call tomorrow.".into()));
        assert_eq!(page.sent.borrow().as_slice(), ["hey", "bye!"]);
        page.lines.borrow_mut().push(said(true, "I'm here now"));
        let out = turn(&mut h, &page, &s, &mut |_, _, _| panic!("no AI"), &|| true).unwrap();
        assert_eq!(out, Outcome::HandedBack);
    }

    #[test]
    fn stopping_while_the_ai_thinks_sends_nothing() {
        let page = Fake::default();
        page.lines.borrow_mut().push(said(false, "hi"));
        let s = teko_core::settings::Settings::default();
        let mut h = held();
        let out = turn(
            &mut h,
            &page,
            &s,
            &mut |_, _, _| turn_says("hey", false, ""),
            &|| false,
        )
        .unwrap();
        assert_eq!(out, Outcome::Going);
        assert!(page.sent.borrow().is_empty());
    }
}
