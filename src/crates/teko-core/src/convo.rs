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

#[cfg(test)]
mod tests {
    use super::*;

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
