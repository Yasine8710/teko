//! Clipboard history (#85): text the person copied, kept only on this PC in its own SQLite file
//! while the setting is on (off by default), capped, never from password managers, wiped in one
//! click. Search is local word and time matching ("invoice an hour ago"); a longer description
//! can ask the AI to pick by meaning (`ai_prompt` / `ai_pick`).

use crate::spoken::fold;
pub use rusqlite::Result;
use rusqlite::{params, Connection};
use std::path::{Path, PathBuf};

/// Most items kept; the oldest go first.
pub const MAX_ITEMS: usize = 300;
/// Longest kept text (characters); longer copies are cut.
pub const MAX_CHARS: usize = 5000;
/// Most results shown.
pub const MAX_RESULTS: usize = 30;
/// Items the AI sees, newest first, each cut to `AI_CHARS`.
pub const AI_ITEMS: usize = 60;
pub const AI_CHARS: usize = 300;

/// Programs whose copies are never kept (password managers), by exe name, lower case.
const PASSWORD_APPS: &[&str] = &[
    "1password",
    "keepass",
    "keepassxc",
    "bitwarden",
    "dashlane",
    "lastpass",
    "enpass",
    "roboform",
    "nordpass",
    "keeper",
    "protonpass",
    "passwordsafe",
];

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct Item {
    pub id: i64,
    pub text: String,
    /// Unix seconds of the copy.
    pub when: i64,
}

pub fn default_path() -> PathBuf {
    crate::settings::default_path().with_file_name("clipboard.db")
}

/// Whether a copy should be kept: real text, not marked private by the app that copied it, and
/// not from a password manager.
pub fn keep(text: &str, marked_private: bool, from_exe: &str) -> bool {
    let exe = from_exe.to_lowercase();
    let exe = exe.strip_suffix(".exe").unwrap_or(&exe);
    !marked_private && !text.trim().is_empty() && !PASSWORD_APPS.iter().any(|p| exe.starts_with(p))
}

pub struct Store {
    conn: Connection,
}

impl Store {
    pub fn open(path: &Path) -> Result<Self> {
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        Self::init(Connection::open(path)?)
    }

    #[cfg(test)]
    fn memory() -> Result<Self> {
        Self::init(Connection::open_in_memory()?)
    }

    fn init(conn: Connection) -> Result<Self> {
        conn.execute_batch(
            "PRAGMA secure_delete = ON;
             CREATE TABLE IF NOT EXISTS clip (
                 id   INTEGER PRIMARY KEY,
                 text TEXT NOT NULL,
                 at   INTEGER NOT NULL
             );",
        )?;
        Ok(Self { conn })
    }

    /// Keeps a copy. The same text copied again moves to the top instead of repeating.
    pub fn add(&self, text: &str, now: i64) -> Result<()> {
        let text: String = text.chars().take(MAX_CHARS).collect();
        self.conn
            .execute("DELETE FROM clip WHERE text = ?1", [&text])?;
        self.conn.execute(
            "INSERT INTO clip (text, at) VALUES (?1, ?2)",
            params![text, now],
        )?;
        self.conn.execute(
            "DELETE FROM clip WHERE id NOT IN (SELECT id FROM clip ORDER BY id DESC LIMIT ?1)",
            [MAX_ITEMS as i64],
        )?;
        Ok(())
    }

    /// Newest first.
    pub fn list(&self) -> Result<Vec<Item>> {
        let mut st = self
            .conn
            .prepare("SELECT id, text, at FROM clip ORDER BY id DESC")?;
        let rows = st.query_map([], |r| {
            Ok(Item {
                id: r.get(0)?,
                text: r.get(1)?,
                when: r.get(2)?,
            })
        })?;
        rows.collect()
    }

    pub fn get(&self, id: i64) -> Result<Option<String>> {
        let mut st = self.conn.prepare("SELECT text FROM clip WHERE id = ?1")?;
        let mut rows = st.query([id])?;
        Ok(match rows.next()? {
            Some(r) => Some(r.get(0)?),
            None => None,
        })
    }

    /// Deletes everything, then VACUUMs so the text leaves the file.
    pub fn wipe_all(&self) -> Result<()> {
        self.conn.execute_batch("DELETE FROM clip; VACUUM;")
    }
}

/// A time the person named ("an hour ago", "20 minutes ago", "today", "yesterday"), as the
/// seconds-ago it points at and how far around it counts. Words used for it are returned too, so
/// they do not count as search words.
fn time_hint(q: &str) -> Option<(i64, i64, Vec<String>)> {
    let words: Vec<String> = fold(q).split_whitespace().map(String::from).collect();
    let num = |w: &str| -> Option<i64> {
        match w {
            "a" | "an" | "one" | "un" | "une" | "ein" | "eine" | "una" => Some(1),
            "two" | "deux" | "zwei" | "dos" => Some(2),
            "three" | "trois" | "drei" | "tres" => Some(3),
            _ => w.parse().ok(),
        }
    };
    for (i, w) in words.iter().enumerate() {
        let unit = match w.as_str() {
            "minute" | "minutes" | "min" | "mins" | "minuten" | "minutos" => 60,
            "hour" | "hours" | "heure" | "heures" | "stunde" | "stunden" | "hora" | "horas" => 3600,
            _ => 0,
        };
        if unit > 0 {
            let n = i.checked_sub(1).and_then(|j| num(&words[j])).unwrap_or(1);
            let mut used = vec![w.clone(), "ago".into(), "il".into(), "y".into(), "a".into()];
            if let Some(j) = i.checked_sub(1) {
                used.push(words[j].clone());
            }
            return Some((n * unit, (n * unit / 2).max(15 * 60), used));
        }
        match w.as_str() {
            "today" | "aujourd'hui" | "heute" | "hoy" => {
                return Some((6 * 3600, 6 * 3600, vec![w.clone()]))
            }
            "yesterday" | "hier" | "gestern" | "ayer" => {
                return Some((30 * 3600, 12 * 3600, vec![w.clone()]))
            }
            _ => {}
        }
    }
    None
}

fn stems(text: &str, skip: &[String]) -> Vec<String> {
    fold(text)
        .split_whitespace()
        .filter(|w| w.chars().count() >= 3 && !skip.iter().any(|s| s == w))
        .filter(|w| {
            ![
                "the", "what", "did", "copy", "copied", "about", "that", "from", "les", "des",
                "une",
            ]
            .contains(w)
        })
        .map(|w| w.chars().take(5).collect())
        .collect()
}

/// Items for `query`, best first: shared words, then closeness to a named time, then newest.
/// An empty query lists the newest.
pub fn search(items: &[Item], query: &str, now: i64) -> Vec<Item> {
    let hint = time_hint(query);
    let skip = hint.as_ref().map(|h| h.2.clone()).unwrap_or_default();
    let q = stems(query, &skip);
    let mut scored: Vec<(i64, &Item)> = items
        .iter()
        .filter_map(|it| {
            let own = stems(&it.text, &[]);
            let words = q.iter().filter(|s| own.contains(s)).count() as i64;
            if !q.is_empty() && words == 0 {
                return None;
            }
            let near = match &hint {
                Some((ago, width, _)) => {
                    let off = ((now - it.when) - ago).abs();
                    if off > *width * 2 {
                        if q.is_empty() {
                            return None;
                        }
                        0
                    } else {
                        2 - (off / width.max(&1)).min(2)
                    }
                }
                None => 0,
            };
            Some((words * 10 + near, it))
        })
        .collect();
    scored.sort_by(|a, b| b.0.cmp(&a.0).then(b.1.id.cmp(&a.1.id)));
    scored
        .into_iter()
        .take(MAX_RESULTS)
        .map(|(_, i)| i.clone())
        .collect()
}

/// The request for an AI pick by meaning: the newest items, numbered, with how long ago each was
/// copied. The answer must be the numbers, best first.
pub fn ai_prompt(items: &[Item], query: &str, now: i64) -> (String, String) {
    let system = "You help someone find something they copied earlier. Below is their clipboard history, newest first, each with an id and how long ago it was copied. Answer ONLY with the ids that match what they describe, best first, separated by commas, at most 5. If nothing matches, answer: none".to_string();
    let mut user = format!("They are looking for: {query}\n\n");
    for it in items.iter().take(AI_ITEMS) {
        let mins = (now - it.when).max(0) / 60;
        let ago = if mins < 60 {
            format!("{mins} min ago")
        } else if mins < 48 * 60 {
            format!("{} h ago", mins / 60)
        } else {
            format!("{} days ago", mins / 1440)
        };
        let text: String = it
            .text
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .chars()
            .take(AI_CHARS)
            .collect();
        user.push_str(&format!("[{}] ({ago}) {text}\n", it.id));
    }
    (system, user)
}

/// The items the AI named, in its order; ids it made up are ignored.
pub fn ai_pick(items: &[Item], answer: &str) -> Vec<Item> {
    let mut out: Vec<Item> = Vec::new();
    for part in answer.split(|c: char| !c.is_ascii_digit()) {
        if let Ok(id) = part.parse::<i64>() {
            if let Some(it) = items.iter().find(|i| i.id == id) {
                if !out.iter().any(|o| o.id == id) {
                    out.push(it.clone());
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(id: i64, text: &str, when: i64) -> Item {
        Item {
            id,
            text: text.into(),
            when,
        }
    }

    #[test]
    fn the_store_dedupes_caps_and_wipes() {
        let s = Store::memory().unwrap();
        s.add("a", 1).unwrap();
        s.add("b", 2).unwrap();
        s.add("a", 3).unwrap();
        let l = s.list().unwrap();
        assert_eq!(
            l.iter().map(|i| i.text.as_str()).collect::<Vec<_>>(),
            ["a", "b"]
        );
        assert_eq!(l[0].when, 3);
        assert_eq!(s.get(l[0].id).unwrap().as_deref(), Some("a"));
        for i in 0..(MAX_ITEMS + 20) {
            s.add(&format!("x{i}"), 10 + i as i64).unwrap();
        }
        let l = s.list().unwrap();
        assert_eq!(l.len(), MAX_ITEMS);
        assert_eq!(l[0].text, format!("x{}", MAX_ITEMS + 19));
        s.add(&"y".repeat(MAX_CHARS + 50), 99).unwrap();
        assert_eq!(s.list().unwrap()[0].text.chars().count(), MAX_CHARS);
        s.wipe_all().unwrap();
        assert!(s.list().unwrap().is_empty());
    }

    #[test]
    fn password_managers_and_private_copies_are_never_kept() {
        assert!(keep("hello", false, "notepad.exe"));
        assert!(
            !keep("hunter2", true, "chrome.exe"),
            "marked private by the app"
        );
        assert!(!keep("hunter2", false, "KeePassXC.exe"));
        assert!(!keep("hunter2", false, "1Password.exe"));
        assert!(!keep("hunter2", false, "Bitwarden.exe"));
        assert!(!keep("   ", false, "notepad.exe"));
    }

    #[test]
    fn words_and_named_times_find_the_right_copy() {
        let now = 100_000;
        let items = vec![
            item(4, "Lunch at noon?", now - 60),
            item(3, "Invoice 2026-114 total 480 EUR", now - 3600),
            item(2, "Invoice 2026-090 total 120 EUR", now - 5 * 86_400),
            item(1, "https://example.com/report", now - 2 * 3600),
        ];
        let ids = |q: &str| {
            search(&items, q, now)
                .iter()
                .map(|i| i.id)
                .collect::<Vec<_>>()
        };
        assert_eq!(ids("what did I copy an hour ago about the invoice")[0], 3);
        assert_eq!(ids("invoice"), [3, 2], "both match, newest first");
        assert_eq!(ids("2 hours ago")[0], 1);
        assert_eq!(ids("il y a deux heures")[0], 1, "French time words");
        assert!(ids("banana").is_empty());
        assert_eq!(ids("").len(), 4);
        assert_eq!(ids("")[0], 4);
    }

    #[test]
    fn the_ai_sees_numbered_items_and_only_real_ids_come_back() {
        let now = 10_000;
        let items = vec![
            item(7, "a  b\nc", now - 120),
            item(5, "old", now - 3 * 86_400),
        ];
        let (_, user) = ai_prompt(&items, "the abc thing", now);
        assert!(user.contains("[7] (2 min ago) a b c"));
        assert!(user.contains("[5] (3 days ago) old"));
        let picked = ai_pick(&items, "5, 99, 7, 5");
        assert_eq!(picked.iter().map(|i| i.id).collect::<Vec<_>>(), [5, 7]);
        assert!(ai_pick(&items, "none").is_empty());
    }
}
