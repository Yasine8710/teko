//! Conversation takeover: Teko carries on a chat for the person in WhatsApp, Instagram,
//! Messenger or Telegram (their web versions, in Teko's own hidden windows), and reaches the
//! person's phone through their own Telegram bot. This module is the pure part: the apps, the
//! settings clean-up, and the Telegram Bot API messages. Plan:
//! knowledge/plans/2026-12-03-conversation-takeover.md.

use serde_json::{json, Value};

/// A chat app Teko can take a conversation over in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct App {
    pub id: &'static str,
    pub name: &'static str,
    /// The web version Teko opens in its own window.
    pub url: &'static str,
}

pub const APPS: [App; 4] = [
    App {
        id: "whatsapp",
        name: "WhatsApp",
        url: "https://web.whatsapp.com/",
    },
    App {
        id: "instagram",
        name: "Instagram",
        url: "https://www.instagram.com/direct/inbox/",
    },
    App {
        id: "messenger",
        name: "Messenger",
        url: "https://www.facebook.com/messages/",
    },
    App {
        id: "telegram",
        name: "Telegram",
        url: "https://web.telegram.org/k/",
    },
];

pub fn app(id: &str) -> Option<&'static App> {
    APPS.iter().find(|a| a.id == id)
}

/// The app a spoken or typed name means ("whatsapp", "insta", "facebook", "tg").
pub fn app_named(name: &str) -> Option<&'static App> {
    let n = name.trim().to_lowercase();
    let id = match n.as_str() {
        "whatsapp" | "whats app" | "wa" | "واتساب" => "whatsapp",
        "instagram" | "insta" | "ig" | "انستغرام" | "انستقرام" => "instagram",
        "messenger" | "facebook" | "fb" | "facebook messenger" | "ماسنجر" | "فيسبوك" => {
            "messenger"
        }
        "telegram" | "tg" | "تيليجرام" | "تلغرام" => "telegram",
        _ => return None,
    };
    app(id)
}

/// The note on Teko's first message in a conversation, when the person left it empty.
pub const DEFAULT_NOTE: &str = "(my assistant Teko is replying for me)";
/// Longest note and style text kept (characters).
const MAX_NOTE: usize = 120;
const MAX_STYLE: usize = 600;

/// Keeps only known apps, once each, in `APPS` order; trims the note and the style.
pub fn tidy(apps: &mut Vec<String>, note: &mut String, style: &mut String) {
    let want: Vec<String> = APPS
        .iter()
        .filter(|a| apps.iter().any(|x| x == a.id))
        .map(|a| a.id.to_string())
        .collect();
    *apps = want;
    *note = note.trim().chars().take(MAX_NOTE).collect();
    *style = style.trim().chars().take(MAX_STYLE).collect();
}

/// How the person writes to one contact (#147): `key` is a rule key ("app|folded name").
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct PersonStyle {
    pub key: String,
    pub style: String,
}

/// The style for a chat: the contact's own when set, else the global one.
pub fn style_for<'a>(global: &'a str, people: &'a [PersonStyle], app: &str, name: &str) -> &'a str {
    let k = rule_key(app, name);
    people
        .iter()
        .find(|p| p.key == k)
        .map_or(global, |p| p.style.as_str())
}

/// Cleans per-contact styles: valid keys only, one per contact (the last wins), no empty
/// style, each as long as the global style at most, `MAX_RULES` of them.
pub fn tidy_person_styles(people: &mut Vec<PersonStyle>) {
    let mut out: Vec<PersonStyle> = Vec::new();
    for p in people.iter().rev() {
        let mut key = vec![p.key.clone()];
        tidy_rules(&mut key);
        let style: String = p.style.trim().chars().take(MAX_STYLE).collect();
        if let (Some(key), false) = (key.pop(), style.is_empty()) {
            if !out.iter().any(|o| o.key == key) {
                out.push(PersonStyle { key, style });
            }
        }
    }
    out.reverse();
    out.truncate(MAX_RULES);
    *people = out;
}

/// "/stop" (any case, "/stop@MyBot" too) from the phone: stop every chat Teko holds (#144).
pub fn is_stop(words: &str) -> bool {
    let w = words.trim().to_ascii_lowercase();
    w == "/stop" || w.starts_with("/stop@")
}

// ---------------------------------------------------------------- pace (#143)

/// The most messages Teko sends in one app in an hour. Instagram and Messenger are strict about
/// automation (they may lock an account), so they get less.
pub fn hourly_cap(app: &str) -> usize {
    match app {
        "instagram" | "messenger" => 20,
        _ => 40,
    }
}

/// Whether one more message fits: fewer than `cap` sent in the hour before `now` (seconds).
pub fn room(sent_at: &[u64], now: u64, cap: usize) -> bool {
    sent_at
        .iter()
        .filter(|&&t| now.saturating_sub(t) < 3600)
        .count()
        < cap
}

// ---------------------------------------------------------------- health (#142)

/// An app's page that keeps failing this long (seconds) is taken for changed: takeover pauses.
pub const BROKEN_AFTER_S: u64 = 60;

/// Whether Teko can still read an app's page. A page loading or a short network cut fails a few
/// reads; only failing for `BROKEN_AFTER_S` in a row pauses it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Health {
    failing_since: Option<u64>,
    pub paused: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HealthChange {
    Paused,
    Resumed,
}

impl Health {
    /// One read at `now` (seconds): `ok` or not. Returns a change to tell the person about.
    pub fn record(&mut self, ok: bool, now: u64) -> Option<HealthChange> {
        if ok {
            self.failing_since = None;
            if self.paused {
                self.paused = false;
                return Some(HealthChange::Resumed);
            }
            return None;
        }
        let since = *self.failing_since.get_or_insert(now);
        if !self.paused && now.saturating_sub(since) >= BROKEN_AFTER_S {
            self.paused = true;
            return Some(HealthChange::Paused);
        }
        None
    }
}

// ---------------------------------------------------------------- rules (#123)

/// What Teko does when someone writes first.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rule {
    /// The Knock card asks (the default).
    Ask,
    /// Teko answers without asking.
    Always,
    /// Teko never knocks for this chat.
    Never,
}

/// At most this many per-contact rules.
pub const MAX_RULES: usize = 100;

/// A per-contact rule as kept in settings: "whatsapp|sara ben ali" (app id, folded name).
pub fn rule_key(app: &str, name: &str) -> String {
    format!("{app}|{}", fold(name))
}

/// The rule for a chat: Never wins, then Always, then the quiet hours (every new chat is
/// answered without asking between `from` and `to`), else Ask.
pub fn rule_for(
    always: &[String],
    never: &[String],
    quiet_hours: bool,
    app: &str,
    name: &str,
) -> Rule {
    let k = rule_key(app, name);
    if never.contains(&k) {
        Rule::Never
    } else if quiet_hours || always.contains(&k) {
        Rule::Always
    } else {
        Rule::Ask
    }
}

fn minutes(hhmm: &str) -> Option<i64> {
    let (h, m) = hhmm.trim().split_once(':')?;
    let (h, m): (i64, i64) = (h.parse().ok()?, m.parse().ok()?);
    ((0..24).contains(&h) && (0..60).contains(&m)).then_some(h * 60 + m)
}

/// Whether `now_of_day` (local seconds since midnight) is inside from..to, which may run past
/// midnight ("23:00" to "07:00"). Empty or equal ends: never.
pub fn in_window(now_of_day: i64, from: &str, to: &str) -> bool {
    let (Some(a), Some(b)) = (minutes(from), minutes(to)) else {
        return false;
    };
    let now = now_of_day / 60;
    match a.cmp(&b) {
        std::cmp::Ordering::Less => a <= now && now < b,
        std::cmp::Ordering::Greater => now >= a || now < b,
        std::cmp::Ordering::Equal => false,
    }
}

/// The daily digest is due: its time has come today and it was not sent today. `today` is any
/// number that changes once a day (local midnight); `sent_on` the one it was last sent on.
pub fn digest_due(now_of_day: i64, at: &str, today: i64, sent_on: i64) -> bool {
    minutes(at).is_some_and(|m| now_of_day / 60 >= m) && sent_on != today
}

/// The digest text: what Teko said for the person today, one line per conversation.
pub fn digest(done: &[String]) -> Option<String> {
    (!done.is_empty()).then(|| {
        format!(
            "Today Teko handled {} conversation{}:\n{}",
            done.len(),
            if done.len() == 1 { "" } else { "s" },
            done.join("\n")
        )
    })
}

/// Keeps rule lists usable: "app|name" with a known app and a name, no repeats, capped.
fn tidy_rules(list: &mut Vec<String>) {
    let mut out: Vec<String> = Vec::new();
    for r in list.iter() {
        let Some((a, n)) = r.split_once('|') else {
            continue;
        };
        if app(a).is_some() && !fold(n).is_empty() {
            let k = rule_key(a, n);
            if !out.contains(&k) {
                out.push(k);
            }
        }
    }
    out.truncate(MAX_RULES);
    *list = out;
}

/// Cleans the rule lists and the times; a contact in both lists keeps Never.
pub fn tidy_rule_settings(
    always: &mut Vec<String>,
    never: &mut Vec<String>,
    times: &mut [&mut String],
) {
    tidy_rules(always);
    tidy_rules(never);
    always.retain(|k| !never.contains(k));
    for t in times.iter_mut() {
        if minutes(t).is_none() {
            t.clear();
        }
    }
}

/// Whether Teko's replies in this chat wait for the person's Send (#145): every chat when
/// `all`, else the people in `draft_for` ("app|folded name", like the rules).
pub fn drafts(all: bool, draft_for: &[String], app: &str, name: &str) -> bool {
    all || draft_for.contains(&rule_key(app, name))
}

/// Cleans the draft list like the rules; "never" wins over it.
pub fn tidy_drafts(draft_for: &mut Vec<String>, never: &[String]) {
    tidy_rules(draft_for);
    draft_for.retain(|k| !never.contains(k));
}

// ---------------------------------------------------------------- log (#146)

/// One conversation Teko handled, for Settings > Conversations. Kept on the PC only.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Handled {
    pub id: u64,
    /// Unix seconds, when Teko let go of the chat.
    pub at: u64,
    pub app: String,
    pub name: String,
    pub summary: String,
    /// What Teko sent, in order.
    pub sent: Vec<String>,
}

/// The log keeps this many conversations; the oldest go first.
pub const LOG_MAX: usize = 200;

/// Adds a conversation at the top of the log with a fresh id.
pub fn log_add(log: &mut Vec<Handled>, mut h: Handled) {
    h.id = log.iter().map(|x| x.id).max().unwrap_or(0) + 1;
    log.insert(0, h);
    log.truncate(LOG_MAX);
}

/// What the AI is told about earlier conversations with one contact (#148): the newest
/// `PAST_CHATS` from the log, each with its summary and the last messages Teko sent. Empty
/// when there are none.
pub const PAST_CHATS: usize = 3;

pub fn past(log: &[Handled], app: &str, name: &str, now: u64) -> String {
    let k = rule_key(app, name);
    let mine: Vec<&Handled> = log
        .iter()
        .filter(|h| rule_key(&h.app, &h.name) == k)
        .take(PAST_CHATS)
        .collect();
    if mine.is_empty() {
        return String::new();
    }
    let mut s = String::from(
        "\nEarlier conversations Teko had with this person for the owner (newest first). Stay consistent with them, never contradict what was said or agreed, and do not repeat them unless it helps:",
    );
    for h in mine {
        let days = now.saturating_sub(h.at) / 86_400;
        let when = match days {
            0 => "today".to_string(),
            1 => "yesterday".to_string(),
            d => format!("{d} days ago"),
        };
        let said: Vec<String> = h.sent[h.sent.len().saturating_sub(4)..]
            .iter()
            .map(|w| {
                format!(
                    "\u{201c}{}\u{201d}",
                    w.chars().take(200).collect::<String>()
                )
            })
            .collect();
        s.push_str(&format!(
            "\n- {when}: {} Teko said: {}",
            h.summary.trim(),
            said.join(" / ")
        ));
    }
    s
}

// ---------------------------------------------------------------- Telegram bot (the phone)

/// A bot token as BotFather gives it: digits, a colon, then 30+ of [A-Za-z0-9_-].
pub fn token_ok(token: &str) -> bool {
    let Some((id, secret)) = token.trim().split_once(':') else {
        return false;
    };
    !id.is_empty()
        && id.chars().all(|c| c.is_ascii_digit())
        && secret.len() >= 30
        && secret
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

/// The Bot API address of `method`. Holds the token: never log it.
pub fn api_url(token: &str, method: &str) -> String {
    format!("https://api.telegram.org/bot{}/{method}", token.trim())
}

/// A 4-digit pairing code from `seed`: only the person who sees Settings can link their chat,
/// so a stranger who finds the bot and sends /start gets nothing.
pub fn pairing_code(seed: u64) -> String {
    format!(
        "{:04}",
        (seed.wrapping_mul(6_364_136_223_846_793_005) >> 33) % 10_000
    )
}

/// One button under a phone notification: its label and what it sends back to Teko.
pub struct Button<'a> {
    pub label: &'a str,
    pub data: &'a str,
}

/// The `sendMessage` body: plain text (no markup, so names can hold any character), with a
/// row of buttons when given.
pub fn send_body(chat: i64, text: &str, buttons: &[Button]) -> Value {
    let mut body = json!({"chat_id": chat, "text": text, "disable_web_page_preview": true});
    if !buttons.is_empty() {
        let row: Vec<Value> = buttons
            .iter()
            .map(|b| json!({"text": b.label, "callback_data": b.data}))
            .collect();
        body["reply_markup"] = json!({"inline_keyboard": [row]});
    }
    body
}

/// What the bot heard from someone.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Heard {
    /// "/start 1234": a pairing try with that code.
    Start { chat: i64, code: String },
    /// A button pressed under one of Teko's notifications.
    Button {
        chat: i64,
        data: String,
        /// Answered with `answerCallbackQuery` so the phone stops spinning.
        query: String,
    },
    /// Anything typed to the bot; `reply_to` is the Teko message it answers, when it does.
    Words {
        chat: i64,
        words: String,
        reply_to: Option<i64>,
    },
}

/// Reads a `getUpdates` answer: what was heard, and the offset to ask from next time.
pub fn read_updates(v: &Value, offset: i64) -> (Vec<Heard>, i64) {
    let mut next = offset;
    let mut out = Vec::new();
    for u in v["result"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
    {
        if let Some(id) = u["update_id"].as_i64() {
            next = next.max(id + 1);
        }
        if let Some(q) = u.get("callback_query") {
            if let (Some(chat), Some(data), Some(query)) = (
                q["message"]["chat"]["id"].as_i64(),
                q["data"].as_str(),
                q["id"].as_str(),
            ) {
                out.push(Heard::Button {
                    chat,
                    data: data.to_string(),
                    query: query.to_string(),
                });
            }
            continue;
        }
        let m = &u["message"];
        let (Some(chat), Some(words)) = (m["chat"]["id"].as_i64(), m["text"].as_str()) else {
            continue;
        };
        if let Some(rest) = words.strip_prefix("/start") {
            out.push(Heard::Start {
                chat,
                code: rest.trim().to_string(),
            });
        } else {
            out.push(Heard::Words {
                chat,
                words: words.to_string(),
                reply_to: m["reply_to_message"]["message_id"].as_i64(),
            });
        }
    }
    (out, next)
}

/// The chat that may pair: a /start with the right code. Every other chat is ignored.
pub fn paired_by(heard: &[Heard], code: &str) -> Option<i64> {
    heard.iter().find_map(|h| match h {
        Heard::Start { chat, code: c } if c == code => Some(*chat),
        _ => None,
    })
}

// ---------------------------------------------------------------- the conversation itself

/// One message of a chat as the app's page shows it. `mine`: sent from the person's account
/// (by them or by Teko).
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Line {
    pub mine: bool,
    pub words: String,
    /// "voice" or "photo" when the message holds one (#150); `words` is then its caption.
    pub media: Option<String>,
    /// The page's handle on a media message, for reading it.
    pub id: String,
}

/// A media message as the AI reads it: what Teko heard or saw in it when it could (#150).
pub fn media_words(kind: &str, caption: &str, understood: Option<&str>) -> String {
    let what = match (kind, understood) {
        ("voice", Some(t)) => format!("[voice note] {t}"),
        ("voice", None) => "[a voice note Teko could not hear]".to_string(),
        (_, Some(t)) => format!("[photo: {t}]"),
        (_, None) => "[a photo Teko could not see]".to_string(),
    };
    match caption.trim() {
        "" => what,
        c => format!("{what} {c}"),
    }
}

/// What the AI is told in a group it answers for one mention (#151).
pub const GROUP_GOAL: &str = "This is a group chat and the owner was mentioned or replied to. Answer only what was asked of the owner, in one short message, then set done. Do not join the rest of the conversation.";

/// What the AI is asked about a photo someone sent.
pub const PHOTO_SYSTEM: &str = "Someone sent this photo in a chat. Describe it in one or two short sentences for a person who cannot see it, including any text in it. Only the description.";

/// Most replies Teko sends in one conversation before it hands it back.
pub const MAX_REPLIES: usize = 40;
/// A conversation with no new message for this long is done (seconds).
pub const SILENCE_DONE_S: u64 = 15 * 60;
/// Messages of the chat the AI sees.
pub const CONTEXT_LINES: usize = 30;

/// The reply inside an AI answer that is still arriving, once its closing quote is there, so
/// Teko sends it at once (the owner: "immediately"), before the AI writes the rest. `None`
/// while it is still being written, or when the reply is empty.
pub fn reply_ready(so_far: &str) -> Option<String> {
    let key = so_far.find("\"reply\"")?;
    let rest = &so_far[key + "\"reply\"".len()..];
    let open = rest.find('"')?;
    if !rest[..open]
        .trim()
        .trim_start_matches(':')
        .trim()
        .is_empty()
    {
        return None; // not `"reply": "`
    }
    let body = &rest[open + 1..];
    let mut esc = false;
    for (i, c) in body.char_indices() {
        match (esc, c) {
            (true, _) => esc = false,
            (false, '\\') => esc = true,
            (false, '"') => {
                let quoted = &rest[open..=open + 1 + i];
                let words: String = serde_json::from_str(quoted).ok()?;
                let words = words.trim();
                return (!words.is_empty()).then(|| words.chars().take(1000).collect());
            }
            _ => {}
        }
    }
    None
}

/// The person wrote in the chat themselves: an outgoing message Teko did not send. Teko then
/// hands the chat back at once. `sent`: everything Teko sent in it, in order.
pub fn person_wrote(lines: &[Line], sent: &[String]) -> bool {
    let Some(first) = sent.first() else {
        return false;
    };
    // Only what came after Teko's first message counts: the chat had the person's own history.
    let Some(start) = lines.iter().position(|l| l.mine && same(&l.words, first)) else {
        return false;
    };
    lines[start..]
        .iter()
        .filter(|l| l.mine)
        .any(|l| !sent.iter().any(|s| same(&l.words, s)))
}

/// The page may show a sent message slightly differently (spaces, a trailing note).
fn same(shown: &str, sent: &str) -> bool {
    let norm = |t: &str| t.split_whitespace().collect::<Vec<_>>().join(" ");
    let (a, b) = (norm(shown), norm(sent));
    a == b || a.starts_with(&b) || b.starts_with(&a)
}

/// The last messages from the other person that Teko has not answered yet (after the last
/// outgoing one), oldest first.
pub fn unanswered(lines: &[Line]) -> Vec<&str> {
    let from = lines.iter().rposition(|l| l.mine).map_or(0, |i| i + 1);
    lines[from..].iter().map(|l| l.words.as_str()).collect()
}

/// Teko's first message in a conversation carries the note, when the person keeps it on.
pub fn with_note(reply: &str, first: bool, note_on: bool, note: &str) -> String {
    if !(first && note_on) {
        return reply.to_string();
    }
    let note = if note.trim().is_empty() {
        DEFAULT_NOTE
    } else {
        note.trim()
    };
    // A space, not a new line: Instagram and Messenger drop line breaks typed into their box.
    format!("{reply} {note}")
}

/// The AI's instructions for one turn of a conversation Teko holds for the person.
pub fn system(style: &str, goal: &str) -> String {
    let mut s = String::from(
        "You write chat messages AS the person who owns this account, to someone they know, because they asked you to keep the conversation going for them. \
Sound like them: short chat messages, their language and tone (match how they wrote before in this chat), no assistant phrasing, never say you are an AI unless asked directly and honestly. \
Answer with ONLY one JSON object: {\"reply\": \"the message to send, or empty to send nothing\", \"done\": true|false, \"ask_person\": \"a question for the person, or empty\", \"summary\": \"when done: one sentence on what was said and anything they must do\"}. \
Never agree to, promise or share for them: money, payments, meetings or times, places, addresses, phone numbers, passwords, codes, photos, or anything personal you do not know from this chat. For those, send a short holding reply (\"let me check and get back to you\") and put the question in ask_person. \
If the other person seems upset, in danger, or the topic is serious (health, legal, a breakup, a death), do not handle it: reply empty and put it in ask_person. \
Set done when the conversation has naturally ended (goodbyes, a thank-you with nothing open) and write the summary. Never send more than one message per turn.",
    );
    if !style.trim().is_empty() {
        s.push_str(&format!("\nHow the person writes: {}", style.trim()));
    }
    if !goal.trim().is_empty() {
        s.push_str(&format!(
            "\nWhat the person wants from this conversation: {}",
            goal.trim()
        ));
    }
    s
}

/// The chat so far for the AI: who said what, the newest last.
pub fn transcript(name: &str, lines: &[Line]) -> String {
    let skip = lines.len().saturating_sub(CONTEXT_LINES);
    let mut t = format!("Chat with {name}:\n");
    for l in &lines[skip..] {
        let who = if l.mine { "Me" } else { name };
        t.push_str(&format!("{who}: {}\n", l.words.trim()));
    }
    t
}

/// What the AI decided for one turn.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Turn {
    pub reply: Option<String>,
    pub done: bool,
    pub ask_person: Option<String>,
    pub summary: Option<String>,
}

/// Reads the AI's turn. Tolerates code fences and chatter around the object; a reply that is
/// not JSON at all is not sent (Teko asks the person instead of guessing).
pub fn read_turn(text: &str) -> Option<Turn> {
    let (start, end) = (text.find('{')?, text.rfind('}')?);
    let v: Value = serde_json::from_str(text.get(start..=end)?).ok()?;
    let field = |k: &str| {
        v[k].as_str()
            .map(str::trim)
            .filter(|t| !t.is_empty())
            .map(str::to_string)
    };
    Some(Turn {
        reply: field("reply").map(|r| r.chars().take(1000).collect()),
        done: v["done"].as_bool().unwrap_or(false),
        ask_person: field("ask_person"),
        summary: field("summary"),
    })
}

/// Which listed chat a spoken or typed contact means (voice command and Ask hand a chat over).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Found {
    One(usize),
    /// Several chats fit: their indexes, at most five, for "which one?".
    Many(Vec<usize>),
    None,
}

/// Lower case, common Latin accents folded, only letters, digits and single spaces.
fn fold(s: &str) -> String {
    let mut out = String::new();
    for c in s.to_lowercase().chars() {
        let c = match c {
            'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' => 'a',
            'ç' => 'c',
            'è' | 'é' | 'ê' | 'ë' => 'e',
            'ì' | 'í' | 'î' | 'ï' => 'i',
            'ñ' => 'n',
            'ò' | 'ó' | 'ô' | 'õ' | 'ö' => 'o',
            'ù' | 'ú' | 'û' | 'ü' => 'u',
            'ý' | 'ÿ' => 'y',
            c if c.is_alphanumeric() => c,
            _ => ' ',
        };
        if c != ' ' || !out.ends_with(' ') {
            out.push(c);
        }
    }
    out.trim().to_string()
}

/// Telegram takes bot uploads up to 50 MB; a little room for the form around the file.
pub const MAX_DOCUMENT: u64 = 45 * 1024 * 1024;

/// A multipart/form-data body for sendDocument: (content type, body).
pub fn document_form(
    chat: i64,
    file_name: &str,
    bytes: &[u8],
    boundary: &str,
) -> (String, Vec<u8>) {
    // A quote or line break in the name would end the header early.
    let name: String = file_name
        .chars()
        .map(|c| if c == '"' || c.is_control() { '_' } else { c })
        .collect();
    let mut b = format!(
        "--{boundary}\r\nContent-Disposition: form-data; name=\"chat_id\"\r\n\r\n{chat}\r\n--{boundary}\r\nContent-Disposition: form-data; name=\"document\"; filename=\"{name}\"\r\nContent-Type: application/octet-stream\r\n\r\n"
    )
    .into_bytes();
    b.extend_from_slice(bytes);
    b.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    (format!("multipart/form-data; boundary={boundary}"), b)
}

/// The chat `contact` means among `names` (as the app lists them). The whole name wins; else
/// every word said must start a word of the name ("sara" fits "Sara Ben Ali", "ben" too).
pub fn find_chat(names: &[&str], contact: &str) -> Found {
    let want = fold(contact);
    if want.is_empty() {
        return Found::None;
    }
    let folded: Vec<String> = names.iter().map(|n| fold(n)).collect();
    let exact: Vec<usize> = (0..names.len()).filter(|&i| folded[i] == want).collect();
    let fits: Vec<usize> = if exact.is_empty() {
        (0..names.len())
            .filter(|&i| {
                let words: Vec<&str> = folded[i].split(' ').collect();
                want.split(' ')
                    .all(|w| words.iter().any(|n| n.starts_with(w)))
            })
            .collect()
    } else {
        exact
    };
    match fits.len() {
        0 => Found::None,
        1 => Found::One(fits[0]),
        _ => Found::Many(fits.into_iter().take(5).collect()),
    }
}

/// One unread chat for "what did I miss": the app's name, who, and the last words the chat
/// list shows (the chat is never opened, so nothing is marked read).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Missed {
    pub app: &'static str,
    pub name: String,
    pub preview: String,
}

/// The AI's instructions for the catch-up summary.
pub const CATCH_UP_SYSTEM: &str = "You tell the person, in a few short lines, what they missed in their chats. One line per person, most important first: who, in which app, and what they want (\"Sara (WhatsApp) asks if you are free tonight\"). Merge several chats from the same person. Plain text, no markdown, no greeting, at most 8 lines. Write in the language of the messages. Do not invent anything the previews do not say.";

/// The unread chats as the AI reads them.
pub fn catch_up_list(missed: &[Missed]) -> String {
    missed
        .iter()
        .map(|m| format!("{} on {}: {}", m.name, m.app, m.preview))
        .collect::<Vec<_>>()
        .join(
            "
",
        )
}

/// Without an AI (no key, or it failed): who wrote, per app, newest previews as they are.
pub fn catch_up_plain(missed: &[Missed]) -> String {
    if missed.is_empty() {
        return "Nothing new in your chats.".into();
    }
    let mut lines = Vec::new();
    for m in missed {
        let p = m.preview.trim();
        lines.push(if p.is_empty() {
            format!("{} ({}) wrote to you", m.name, m.app)
        } else {
            let short: String = p.chars().take(80).collect();
            format!("{} ({}): {short}", m.name, m.app)
        });
    }
    lines.join(
        "
",
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catch_up_lists_every_unread_chat_without_an_ai() {
        let m = |app, name: &str, preview: &str| Missed {
            app,
            name: name.into(),
            preview: preview.into(),
        };
        assert_eq!(catch_up_plain(&[]), "Nothing new in your chats.");
        let missed = [
            m("WhatsApp", "Sara", "are you free tonight?"),
            m("Instagram", "Adam", ""),
            m("Telegram", "Lina", &"x".repeat(100)),
        ];
        let plain = catch_up_plain(&missed);
        assert_eq!(plain.lines().count(), 3);
        assert!(plain.starts_with("Sara (WhatsApp): are you free tonight?"));
        assert!(plain.contains("Adam (Instagram) wrote to you"));
        assert_eq!(
            plain.lines().nth(2).unwrap().chars().count(),
            "Lina (Telegram): ".len() + 80
        );
        assert_eq!(
            catch_up_list(&missed[..1]),
            "Sara on WhatsApp: are you free tonight?"
        );
    }

    #[test]
    fn a_file_goes_to_the_phone_as_one_form_part() {
        let (ct, body) = document_form(42, "CV \"final\".pdf", b"%PDF", "XyZ");
        assert_eq!(ct, "multipart/form-data; boundary=XyZ");
        let text = String::from_utf8(body).unwrap();
        assert!(text.starts_with(
            "--XyZ\r\nContent-Disposition: form-data; name=\"chat_id\"\r\n\r\n42\r\n"
        ));
        assert!(text.contains("filename=\"CV _final_.pdf\"\r\n"));
        assert!(text.ends_with("\r\n\r\n%PDF\r\n--XyZ--\r\n"));
    }

    #[test]
    fn stop_from_the_phone_is_only_the_command() {
        assert!(is_stop("/stop") && is_stop(" /STOP ") && is_stop("/stop@teko_bot"));
        assert!(!is_stop("stop") && !is_stop("/stopwatch") && !is_stop("please /stop"));
    }

    #[test]
    fn replies_are_capped_per_app_and_hour() {
        assert_eq!(hourly_cap("instagram"), 20);
        assert_eq!(hourly_cap("whatsapp"), 40);
        let sent: Vec<u64> = (0..20).map(|i| 1000 + i).collect();
        assert!(!room(&sent, 2000, 20));
        assert!(room(&sent, 2000, 21));
        assert!(room(&sent, 1000 + 3600, 20), "the first one left the hour");
        assert!(room(&[], 0, 20));
    }

    #[test]
    fn a_page_that_keeps_failing_pauses_once_and_resumes_on_a_good_read() {
        let mut h = Health::default();
        assert_eq!(h.record(false, 100), None);
        assert_eq!(h.record(true, 130), None, "a short failure is forgotten");
        assert_eq!(h.record(false, 200), None);
        assert_eq!(h.record(false, 259), None);
        assert_eq!(h.record(false, 260), Some(HealthChange::Paused));
        assert!(h.paused);
        assert_eq!(h.record(false, 400), None, "said once");
        assert_eq!(h.record(true, 401), Some(HealthChange::Resumed));
        assert!(!h.paused);
    }

    #[test]
    fn rules_pick_never_then_always_then_quiet_hours() {
        let always = vec![rule_key("whatsapp", "Mom")];
        let never = vec![rule_key("whatsapp", "Karim B.")];
        assert_eq!(always[0], "whatsapp|mom");
        assert_eq!(
            rule_for(&always, &never, false, "whatsapp", " MOM "),
            Rule::Always
        );
        assert_eq!(
            rule_for(&always, &never, false, "instagram", "Mom"),
            Rule::Ask,
            "per app"
        );
        assert_eq!(
            rule_for(&always, &never, true, "whatsapp", "karim b"),
            Rule::Never
        );
        assert_eq!(
            rule_for(&always, &never, true, "telegram", "Lina"),
            Rule::Always
        );
        assert_eq!(
            rule_for(&always, &never, false, "telegram", "Lina"),
            Rule::Ask
        );
    }

    #[test]
    fn quiet_hours_may_run_past_midnight() {
        let at = |h: i64, m: i64| h * 3600 + m * 60;
        assert!(in_window(at(23, 30), "23:00", "07:00"));
        assert!(in_window(at(6, 59), "23:00", "07:00"));
        assert!(!in_window(at(7, 0), "23:00", "07:00"));
        assert!(!in_window(at(12, 0), "23:00", "07:00"));
        assert!(in_window(at(13, 0), "12:30", "14:00"));
        assert!(!in_window(at(14, 0), "12:30", "14:00"));
        assert!(!in_window(at(1, 0), "", "07:00"));
        assert!(!in_window(at(1, 0), "07:00", "07:00"));
    }

    #[test]
    fn the_digest_goes_once_a_day_after_its_time() {
        assert!(!digest_due(20 * 3600, "21:00", 5, 4));
        assert!(digest_due(21 * 3600, "21:00", 5, 4));
        assert!(!digest_due(22 * 3600, "21:00", 5, 5), "already sent today");
        assert!(!digest_due(22 * 3600, "", 5, 4), "off");
        assert_eq!(digest(&[]), None);
        assert_eq!(
            digest(&["Sara (WhatsApp): she'll call tomorrow.".into()]).unwrap(),
            "Today Teko handled 1 conversation:\nSara (WhatsApp): she'll call tomorrow."
        );
    }

    #[test]
    fn past_conversations_with_the_same_contact_are_recalled() {
        let h = |name: &str, at: u64, summary: &str, sent: &[&str]| Handled {
            id: 0,
            at,
            app: "whatsapp".into(),
            name: name.into(),
            summary: summary.into(),
            sent: sent.iter().map(|s| s.to_string()).collect(),
        };
        let now = 10 * 86_400;
        let log = vec![
            h(
                "Sara",
                now - 100,
                "She'll call tomorrow.",
                &["hey!", "a", "b", "c", "tomorrow works"],
            ),
            h("Karim", now - 100, "Lunch Friday.", &["sure"]),
            h(
                "sara",
                now - 86_400 * 3,
                "Asked about the keys.",
                &["they're with mom"],
            ),
        ];
        let p = past(&log, "whatsapp", "SARA", now);
        assert!(p.contains("today: She'll call tomorrow. Teko said: \u{201c}a\u{201d}"));
        assert!(!p.contains("hey!"), "only the last four messages");
        assert!(p.contains("3 days ago: Asked about the keys."));
        assert!(!p.contains("Lunch"), "other contacts stay out");
        assert_eq!(past(&log, "instagram", "Sara", now), "");
    }

    #[test]
    fn media_reads_as_what_teko_heard_or_saw() {
        assert_eq!(
            media_words("voice", "", Some("call me at 5")),
            "[voice note] call me at 5"
        );
        assert_eq!(
            media_words("photo", "look!", Some("a cat on a sofa")),
            "[photo: a cat on a sofa] look!"
        );
        assert_eq!(
            media_words("photo", "", None),
            "[a photo Teko could not see]"
        );
        assert_eq!(
            media_words("voice", "", None),
            "[a voice note Teko could not hear]"
        );
    }

    #[test]
    fn the_log_is_newest_first_and_capped() {
        let one = |n: &str| Handled {
            id: 0,
            at: 5,
            app: "whatsapp".into(),
            name: n.into(),
            summary: String::new(),
            sent: vec!["hi".into()],
        };
        let mut log = Vec::new();
        log_add(&mut log, one("Sara"));
        log_add(&mut log, one("Karim"));
        assert_eq!((log[0].name.as_str(), log[0].id), ("Karim", 2));
        assert_eq!(log[1].id, 1);
        for _ in 0..LOG_MAX {
            log_add(&mut log, one("x"));
        }
        assert_eq!(log.len(), LOG_MAX);
        assert!(log.iter().all(|h| h.name == "x"), "the oldest went first");
    }

    #[test]
    fn a_contact_style_wins_over_the_global_one() {
        let ps = |k: &str, s: &str| PersonStyle {
            key: k.into(),
            style: s.into(),
        };
        let mut people = vec![
            ps("whatsapp|Mom", "warm, Darija"),
            ps("whatsapp| ", "x"),
            ps("telegram|boss", "  "),
            ps("telegram|boss", "formal, French"),
            ps("whatsapp|mom", "warm, short, Darija"),
        ];
        tidy_person_styles(&mut people);
        assert_eq!(
            people,
            [
                ps("telegram|boss", "formal, French"),
                ps("whatsapp|mom", "warm, short, Darija")
            ]
        );
        assert_eq!(
            style_for("casual", &people, "whatsapp", "Mom"),
            "warm, short, Darija"
        );
        assert_eq!(style_for("casual", &people, "instagram", "Mom"), "casual");
    }

    #[test]
    fn drafts_are_for_everyone_or_the_people_listed() {
        let list = vec![rule_key("whatsapp", "Sara Ben Ali")];
        assert!(drafts(false, &list, "whatsapp", "sara ben ali"));
        assert!(!drafts(false, &list, "instagram", "Sara Ben Ali"));
        assert!(drafts(true, &[], "telegram", "Anyone"));
        let mut d = vec!["whatsapp|Sara".into(), "whatsapp|sara".into(), "x|y".into()];
        tidy_drafts(&mut d, &["telegram|lina".into()]);
        assert_eq!(d, ["whatsapp|sara"]);
        tidy_drafts(&mut d, &["whatsapp|sara".into()]);
        assert!(d.is_empty(), "never wins");
    }

    #[test]
    fn rule_settings_are_cleaned() {
        let mut always = vec![
            "whatsapp|Mom".into(),
            "whatsapp|mom".into(),
            "snapchat|x".into(),
            "whatsapp| ".into(),
            "telegram|Lina".into(),
        ];
        let mut never = vec!["telegram|lina".into(), "bad".into()];
        let (mut from, mut to) = ("23:00".to_string(), "25:00".to_string());
        tidy_rule_settings(&mut always, &mut never, &mut [&mut from, &mut to]);
        assert_eq!(always, ["whatsapp|mom"]);
        assert_eq!(never, ["telegram|lina"]);
        assert_eq!((from.as_str(), to.as_str()), ("23:00", ""));
    }

    #[test]
    fn a_spoken_contact_finds_its_chat() {
        let names = ["Sara Ben Ali", "Sami", "Léa Martin", "Lea M", "Mom ❤️"];
        assert_eq!(find_chat(&names, "sara"), Found::One(0));
        assert_eq!(find_chat(&names, "Ben"), Found::One(0));
        assert_eq!(find_chat(&names, "lea martin"), Found::One(2));
        assert_eq!(find_chat(&names, "Lea"), Found::Many(vec![2, 3]));
        assert_eq!(find_chat(&names, "mom"), Found::One(4));
        assert_eq!(find_chat(&names, "sa"), Found::Many(vec![0, 1]));
        assert_eq!(find_chat(&names, "Sami"), Found::One(1));
        assert_eq!(find_chat(&names, "Karim"), Found::None);
        assert_eq!(find_chat(&names, "  "), Found::None);
        assert_eq!(find_chat(&[], "sara"), Found::None);
    }

    fn line(mine: bool, w: &str) -> Line {
        Line {
            mine,
            words: w.into(),
            ..Default::default()
        }
    }

    #[test]
    fn the_reply_is_ready_the_moment_its_quote_closes() {
        let full = r#"{"reply": "hey! \"cinema\" at 9?", "done": false, "summary": ""}"#;
        let cut = full.find(", \"done\"").unwrap();
        assert_eq!(reply_ready(&full[..cut - 3]), None, "still being written");
        assert_eq!(
            reply_ready(&full[..cut]).as_deref(),
            Some("hey! \"cinema\" at 9?")
        );
        assert_eq!(reply_ready(full).as_deref(), Some("hey! \"cinema\" at 9?"));
        assert_eq!(reply_ready(r#"{"reply": "  ", "done": true"#), None);
        assert_eq!(reply_ready(r#"{"reply": null, "#), None);
        assert_eq!(reply_ready("```json\n{\"reply\":\"ok\""), Some("ok".into()));
        assert_eq!(reply_ready("{\"done\": true"), None);
    }

    #[test]
    fn the_person_writing_themselves_takes_the_chat_back() {
        let sent = vec!["sure, 9 works".to_string()];
        let mut lines = vec![
            line(true, "old message from me"),
            line(false, "tonight?"),
            line(
                true,
                "sure,  9 works\n(my assistant Teko is replying for me)",
            ),
            line(false, "great"),
        ];
        assert!(
            !person_wrote(&lines, &sent),
            "history before Teko does not count"
        );
        lines.push(line(true, "actually make it 10"));
        assert!(person_wrote(&lines, &sent));
        assert!(!person_wrote(&lines, &[]), "nothing sent yet");
    }

    #[test]
    fn unanswered_is_what_came_after_the_last_outgoing() {
        let lines = [
            line(false, "a"),
            line(true, "b"),
            line(false, "c"),
            line(false, "d"),
        ];
        assert_eq!(unanswered(&lines), ["c", "d"]);
        assert_eq!(unanswered(&[line(false, "hi")]), ["hi"]);
        assert!(unanswered(&[line(true, "x")]).is_empty());
    }

    #[test]
    fn the_note_goes_on_the_first_message_only() {
        assert_eq!(
            with_note("hey", true, true, ""),
            format!("hey {DEFAULT_NOTE}")
        );
        assert_eq!(with_note("hey", true, true, " (Teko) "), "hey (Teko)");
        assert_eq!(with_note("hey", false, true, ""), "hey");
        assert_eq!(with_note("hey", true, false, ""), "hey");
    }

    #[test]
    fn turns_are_read_safely() {
        let t = read_turn("```json\n{\"reply\": \" let me check \", \"done\": false, \"ask_person\": \"Can you come Friday at 8?\", \"summary\": \"\"}\n```").unwrap();
        assert_eq!(t.reply.as_deref(), Some("let me check"));
        assert_eq!(t.ask_person.as_deref(), Some("Can you come Friday at 8?"));
        assert_eq!(t.summary, None);
        assert!(!t.done);
        assert_eq!(read_turn("sure!"), None);
        let done = read_turn(
            "{\"reply\": \"bye!\", \"done\": true, \"summary\": \"She'll call tomorrow.\"}",
        )
        .unwrap();
        assert!(done.done && done.summary.is_some());
    }

    #[test]
    fn the_ai_sees_the_last_messages_and_the_rules() {
        let lines: Vec<Line> = (0..40)
            .map(|i| line(i % 2 == 0, &format!("m{i}")))
            .collect();
        let t = transcript("Sara", &lines);
        assert!(!t.contains("m9\n") && t.contains("Me: m10\n") && t.contains("Sara: m39\n"));
        let s = system("short, Darija", "find out if she has the notes");
        assert!(s.contains("Darija") && s.contains("notes") && s.contains("ask_person"));
        assert!(s.contains("money") && s.contains("passwords"));
    }

    #[test]
    fn apps_are_known_by_their_everyday_names() {
        assert_eq!(app_named("Insta").unwrap().id, "instagram");
        assert_eq!(app_named(" facebook ").unwrap().id, "messenger");
        assert_eq!(app_named("واتساب").unwrap().id, "whatsapp");
        assert!(app_named("snapchat").is_none());
        assert!(APPS.iter().all(|a| a.url.starts_with("https://")));
    }

    #[test]
    fn settings_keep_known_apps_once_in_order() {
        let mut apps = vec![
            "telegram".to_string(),
            "tiktok".into(),
            "whatsapp".into(),
            "telegram".into(),
        ];
        let (mut note, mut style) = ("  hi  ".to_string(), "x".repeat(700));
        tidy(&mut apps, &mut note, &mut style);
        assert_eq!(apps, ["whatsapp", "telegram"]);
        assert_eq!(note, "hi");
        assert_eq!(style.chars().count(), 600);
    }

    #[test]
    fn bot_tokens_and_pairing() {
        assert!(token_ok("123456789:AAHdqTcvCH1vGWJxfSeofSAs0K5PALDsaw"));
        assert!(!token_ok("AAHdqTcvCH1vGWJxfSeofSAs0K5PALDsaw"));
        assert!(!token_ok("12a:AAHdqTcvCH1vGWJxfSeofSAs0K5PALDsaw"));
        assert!(!token_ok("123:short"));
        assert_eq!(
            api_url(" 1:abc ", "getMe"),
            "https://api.telegram.org/bot1:abc/getMe"
        );
        let code = pairing_code(42);
        assert_eq!(code.len(), 4);
        assert_eq!(code, pairing_code(42));
        assert_ne!(code, pairing_code(43));
    }

    #[test]
    fn notifications_carry_buttons() {
        let b = send_body(
            7,
            "Sara wrote to you",
            &[
                Button {
                    label: "Let Teko reply",
                    data: "yes:1",
                },
                Button {
                    label: "I'll answer",
                    data: "no:1",
                },
            ],
        );
        assert_eq!(b["chat_id"], 7);
        assert_eq!(
            b["reply_markup"]["inline_keyboard"][0][1]["callback_data"],
            "no:1"
        );
        assert!(send_body(7, "x", &[]).get("reply_markup").is_none());
    }

    #[test]
    fn updates_read_starts_buttons_and_replies() {
        let v = json!({"ok": true, "result": [
            {"update_id": 10, "message": {"chat": {"id": 5}, "text": "/start 0042"}},
            {"update_id": 11, "message": {"chat": {"id": 9}, "text": "/start 1111"}},
            {"update_id": 12, "callback_query": {"id": "q1", "data": "yes:3", "message": {"chat": {"id": 5}}}},
            {"update_id": 13, "message": {"chat": {"id": 5}, "text": "tell her friday works", "reply_to_message": {"message_id": 77}}},
            {"update_id": 14, "message": {"chat": {"id": 5}, "photo": []}}
        ]});
        let (heard, next) = read_updates(&v, 3);
        assert_eq!(next, 15);
        assert_eq!(heard.len(), 4);
        assert_eq!(paired_by(&heard, "0042"), Some(5));
        assert_eq!(paired_by(&heard, "9999"), None);
        assert_eq!(
            heard[2],
            Heard::Button {
                chat: 5,
                data: "yes:3".into(),
                query: "q1".into()
            }
        );
        assert_eq!(
            heard[3],
            Heard::Words {
                chat: 5,
                words: "tell her friday works".into(),
                reply_to: Some(77)
            }
        );
        assert_eq!(read_updates(&json!({"ok": false}), 4), (vec![], 4));
    }
}
