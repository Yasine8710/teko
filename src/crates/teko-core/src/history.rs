//! Local chat history: threads and messages in SQLite, full-text search with FTS5.
//!
//! The bundled SQLite build ships FTS5 (`fts5_is_available` test), so there is no LIKE fallback.

use rusqlite::{params, Connection, OptionalExtension, Row};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

pub use rusqlite::Error;
pub type Result<T> = rusqlite::Result<T>;

/// Marks around matched words in `Hit::snippet`. Control chars, so the UI splits on them and
/// renders with textContent: message text can never inject markup.
pub const MARK_START: char = '\u{2}';
pub const MARK_END: char = '\u{3}';

/// Index = version - 1. Append only; never edit a shipped migration.
const MIGRATIONS: &[&str] = &[
    "CREATE TABLE threads (
        id INTEGER PRIMARY KEY,
        title TEXT NOT NULL,
        created INTEGER NOT NULL,
        updated INTEGER NOT NULL,
        model TEXT NOT NULL
     );
     CREATE TABLE messages (
        id INTEGER PRIMARY KEY,
        thread_id INTEGER NOT NULL REFERENCES threads(id) ON DELETE CASCADE,
        role TEXT NOT NULL CHECK (role IN ('user', 'assistant', 'system')),
        content TEXT NOT NULL,
        attachments TEXT NOT NULL DEFAULT '[]',
        created INTEGER NOT NULL
     );
     CREATE INDEX messages_thread ON messages(thread_id, id);
     CREATE INDEX threads_updated ON threads(updated DESC);
     CREATE VIRTUAL TABLE messages_fts USING fts5(
        content, content='messages', content_rowid='id', tokenize='unicode61 remove_diacritics 2'
     );
     CREATE TRIGGER messages_ai AFTER INSERT ON messages BEGIN
        INSERT INTO messages_fts(rowid, content) VALUES (new.id, new.content);
     END;
     CREATE TRIGGER messages_ad AFTER DELETE ON messages BEGIN
        INSERT INTO messages_fts(messages_fts, rowid, content) VALUES ('delete', old.id, old.content);
     END;
     CREATE TRIGGER messages_au AFTER UPDATE ON messages BEGIN
        INSERT INTO messages_fts(messages_fts, rowid, content) VALUES ('delete', old.id, old.content);
        INSERT INTO messages_fts(rowid, content) VALUES (new.id, new.content);
     END;",
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Thread {
    pub id: i64,
    pub title: String,
    /// Unix milliseconds.
    pub created: i64,
    pub updated: i64,
    pub model: String,
    /// What started it: the first message's first attachment as "kind/name"; empty for words only.
    pub lead: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Message {
    pub id: i64,
    pub thread_id: i64,
    /// "user", "assistant" or "system".
    pub role: String,
    pub content: String,
    /// JSON array of attachment descriptors, as the app wrote it.
    pub attachments: serde_json::Value,
    pub created: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hit {
    pub thread_id: i64,
    pub message_id: i64,
    pub thread_title: String,
    /// Matched words wrapped in `MARK_START` / `MARK_END`.
    pub snippet: String,
    pub created: i64,
}

/// `%APPDATA%\Teko\history.db`, next to settings.json.
pub fn default_path() -> PathBuf {
    crate::settings::default_path().with_file_name("history.db")
}

pub struct Store {
    conn: Connection,
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64)
}

fn thread_row(r: &Row) -> Result<Thread> {
    Ok(Thread {
        id: r.get(0)?,
        title: r.get(1)?,
        created: r.get(2)?,
        updated: r.get(3)?,
        model: r.get(4)?,
        lead: r.get(5)?,
    })
}

/// The columns `thread_row` reads.
const THREAD_COLS: &str = "id, title, created, updated, model,
    COALESCE((SELECT json_extract(m.attachments, '$[0].kind') || '/' || json_extract(m.attachments, '$[0].name')
              FROM messages m WHERE m.thread_id = threads.id ORDER BY m.id LIMIT 1), '')";

/// User text -> FTS5 query: every word quoted (so `"`, `AND`, `*` are literal) and
/// prefix-matched, words ANDed. None when there is no word.
fn fts_query(q: &str) -> Option<String> {
    let words: Vec<String> = q
        .split_whitespace()
        .map(|w| format!("\"{}\"*", w.replace('"', "\"\"")))
        .collect();
    (!words.is_empty()).then(|| words.join(" "))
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

    fn init(mut conn: Connection) -> Result<Self> {
        conn.execute_batch(
            "PRAGMA foreign_keys = ON;
             PRAGMA secure_delete = ON;
             CREATE TABLE IF NOT EXISTS schema_version (version INTEGER NOT NULL);",
        )?;
        let tx = conn.transaction()?;
        let v: i64 = tx
            .query_row("SELECT version FROM schema_version", [], |r| r.get(0))
            .optional()?
            .unwrap_or(0);
        // A newer app's file (v > len) is left untouched rather than "downgraded".
        if v < MIGRATIONS.len() as i64 {
            for sql in &MIGRATIONS[v as usize..] {
                tx.execute_batch(sql)?;
            }
            tx.execute("DELETE FROM schema_version", [])?;
            tx.execute(
                "INSERT INTO schema_version (version) VALUES (?1)",
                [MIGRATIONS.len() as i64],
            )?;
        }
        tx.commit()?;
        Ok(Self { conn })
    }

    pub fn new_thread(&self, title: &str, model: &str) -> Result<Thread> {
        let t = now_ms();
        self.conn.execute(
            "INSERT INTO threads (title, created, updated, model) VALUES (?1, ?2, ?2, ?3)",
            params![title, t, model],
        )?;
        Ok(Thread {
            id: self.conn.last_insert_rowid(),
            title: title.into(),
            created: t,
            updated: t,
            model: model.into(),
            lead: String::new(),
        })
    }

    /// Most recently updated first.
    pub fn list_threads(&self, limit: u32, offset: u32) -> Result<Vec<Thread>> {
        let mut st = self.conn.prepare(&format!(
            "SELECT {THREAD_COLS} FROM threads ORDER BY updated DESC, id DESC LIMIT ?1 OFFSET ?2"
        ))?;
        let rows = st.query_map(params![limit, offset], thread_row)?;
        rows.collect()
    }

    /// The thread and its messages, oldest first. None if it does not exist.
    pub fn thread(&self, id: i64) -> Result<Option<(Thread, Vec<Message>)>> {
        let Some(t) = self
            .conn
            .query_row(
                &format!("SELECT {THREAD_COLS} FROM threads WHERE id = ?1"),
                [id],
                thread_row,
            )
            .optional()?
        else {
            return Ok(None);
        };
        let mut st = self.conn.prepare(
            "SELECT id, thread_id, role, content, attachments, created FROM messages
             WHERE thread_id = ?1 ORDER BY id",
        )?;
        let msgs = st
            .query_map([id], |r| {
                let raw: String = r.get(4)?;
                Ok(Message {
                    id: r.get(0)?,
                    thread_id: r.get(1)?,
                    role: r.get(2)?,
                    content: r.get(3)?,
                    attachments: serde_json::from_str(&raw).unwrap_or_default(),
                    created: r.get(5)?,
                })
            })?
            .collect::<Result<_>>()?;
        Ok(Some((t, msgs)))
    }

    /// Appends a message and bumps the thread's `updated`. Fails for an unknown thread or role.
    pub fn add_message(
        &self,
        thread_id: i64,
        role: &str,
        content: &str,
        attachments: &serde_json::Value,
    ) -> Result<i64> {
        let t = now_ms();
        let att = if attachments.is_null() {
            "[]".to_string()
        } else {
            attachments.to_string()
        };
        self.conn.execute(
            "INSERT INTO messages (thread_id, role, content, attachments, created)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![thread_id, role, content, att, t],
        )?;
        let id = self.conn.last_insert_rowid();
        self.conn.execute(
            "UPDATE threads SET updated = max(updated, ?2) WHERE id = ?1",
            params![thread_id, t],
        )?;
        Ok(id)
    }

    /// False if the thread does not exist.
    pub fn set_thread_model(&self, id: i64, model: &str) -> Result<bool> {
        let n = self.conn.execute(
            "UPDATE threads SET model = ?2 WHERE id = ?1",
            params![id, model],
        )?;
        Ok(n > 0)
    }

    /// False if the thread does not exist.
    pub fn rename_thread(&self, id: i64, title: &str) -> Result<bool> {
        let n = self.conn.execute(
            "UPDATE threads SET title = ?2 WHERE id = ?1",
            params![id, title],
        )?;
        Ok(n > 0)
    }

    /// Deletes the thread and its messages. False if it did not exist.
    pub fn delete_thread(&self, id: i64) -> Result<bool> {
        Ok(self
            .conn
            .execute("DELETE FROM threads WHERE id = ?1", [id])?
            > 0)
    }

    /// Deletes every thread and message, then VACUUMs so the text leaves the file.
    pub fn wipe_all(&self) -> Result<()> {
        self.conn.execute_batch(
            "DELETE FROM messages; DELETE FROM threads;
             INSERT INTO messages_fts(messages_fts) VALUES ('rebuild');
             VACUUM;",
        )
    }

    /// Best matches first (bm25), at most 50. Empty query gives no hits.
    pub fn search(&self, query: &str) -> Result<Vec<Hit>> {
        let Some(q) = fts_query(query) else {
            return Ok(Vec::new());
        };
        let mut st = self.conn.prepare(
            "SELECT m.thread_id, m.id, t.title,
                    snippet(messages_fts, 0, char(2), char(3), '…', 12), m.created
             FROM messages_fts JOIN messages m ON m.id = messages_fts.rowid
             JOIN threads t ON t.id = m.thread_id
             WHERE messages_fts MATCH ?1 ORDER BY bm25(messages_fts) LIMIT 50",
        )?;
        let rows = st.query_map([q], |r| {
            Ok(Hit {
                thread_id: r.get(0)?,
                message_id: r.get(1)?,
                thread_title: r.get(2)?,
                snippet: r.get(3)?,
                created: r.get(4)?,
            })
        })?;
        rows.collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn store_with(msgs: &[&str]) -> (Store, i64) {
        let s = Store::memory().unwrap();
        let t = s.new_thread("Trip", "gemini-2.5-flash").unwrap();
        for m in msgs {
            s.add_message(t.id, "user", m, &json!([])).unwrap();
        }
        (s, t.id)
    }

    #[test]
    fn a_thread_knows_what_started_it() {
        let (s, words) = store_with(&["hi"]);
        let dropped = s.new_thread("video-studio", "").unwrap();
        let folder = json!([{"kind": "text", "name": "video-studio", "text": "Folder"}, {"kind": "pdf", "name": "b.pdf"}]);
        s.add_message(dropped.id, "user", "", &folder).unwrap();
        s.add_message(
            dropped.id,
            "user",
            "",
            &json!([{"kind": "image", "name": "x.png"}]),
        )
        .unwrap();
        let leads: Vec<_> = s
            .list_threads(10, 0)
            .unwrap()
            .into_iter()
            .map(|t| (t.id, t.lead))
            .collect();
        assert_eq!(
            leads,
            [
                (dropped.id, "text/video-studio".to_string()),
                (words, String::new())
            ]
        );
        assert_eq!(
            s.thread(dropped.id).unwrap().unwrap().0.lead,
            "text/video-studio"
        );
    }

    #[test]
    fn set_thread_model_changes_only_that_thread() {
        let (s, t) = store_with(&["hi"]);
        let other = s.new_thread("Other", "m0").unwrap();
        assert!(s.set_thread_model(t, "gemini|m2").unwrap());
        assert_eq!(s.thread(t).unwrap().unwrap().0.model, "gemini|m2");
        assert_eq!(s.thread(other.id).unwrap().unwrap().0.model, "m0");
        assert!(!s.set_thread_model(999, "x").unwrap());
    }

    #[test]
    fn fts5_is_available() {
        let s = Store::memory().unwrap();
        let ok: i64 = s
            .conn
            .query_row("SELECT sqlite_compileoption_used('ENABLE_FTS5')", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(ok, 1);
    }

    #[test]
    fn open_creates_dir_and_reopen_keeps_data_and_version() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("Teko").join("history.db");
        let id = {
            let s = Store::open(&p).unwrap();
            let t = s.new_thread("A", "m").unwrap();
            s.add_message(t.id, "user", "hello", &json!([])).unwrap();
            t.id
        };
        let s = Store::open(&p).unwrap();
        assert_eq!(s.thread(id).unwrap().unwrap().1.len(), 1);
        let v: i64 = s
            .conn
            .query_row("SELECT version FROM schema_version", [], |r| r.get(0))
            .unwrap();
        assert_eq!(v, MIGRATIONS.len() as i64);
    }

    #[test]
    fn default_path_is_next_to_settings() {
        assert_eq!(
            default_path().parent(),
            crate::settings::default_path().parent()
        );
        assert!(default_path().ends_with("Teko/history.db"));
    }

    #[test]
    fn messages_round_trip_in_order_with_attachments() {
        let s = Store::memory().unwrap();
        let t = s.new_thread("T", "claude").unwrap();
        let att = json!([{"kind": "image", "path": "C:\\shot.png"}]);
        s.add_message(t.id, "user", "look", &att).unwrap();
        s.add_message(t.id, "assistant", "a cat", &serde_json::Value::Null)
            .unwrap();
        let (th, m) = s.thread(t.id).unwrap().unwrap();
        assert_eq!(th.model, "claude");
        assert_eq!(m.len(), 2);
        assert_eq!(
            (m[0].role.as_str(), m[0].attachments.clone()),
            ("user", att)
        );
        assert_eq!(
            (m[1].content.as_str(), m[1].attachments.clone()),
            ("a cat", json!([]))
        );
    }

    #[test]
    fn bad_role_and_unknown_thread_are_rejected() {
        let (s, id) = store_with(&[]);
        assert!(s.add_message(id, "hacker", "x", &json!([])).is_err());
        assert!(s.add_message(id + 99, "user", "x", &json!([])).is_err());
        assert!(s.thread(id + 99).unwrap().is_none());
    }

    #[test]
    fn list_threads_newest_updated_first_with_paging() {
        let s = Store::memory().unwrap();
        let a = s.new_thread("a", "m").unwrap();
        let b = s.new_thread("b", "m").unwrap();
        let c = s.new_thread("c", "m").unwrap();
        // Force distinct times: same-millisecond inserts tie on `updated`.
        s.conn
            .execute_batch(&format!(
                "UPDATE threads SET updated = 1 WHERE id = {}; UPDATE threads SET updated = 2 WHERE id = {}; UPDATE threads SET updated = 3 WHERE id = {};",
                a.id, b.id, c.id
            ))
            .unwrap();
        s.add_message(a.id, "user", "bump", &json!([])).unwrap();
        let ids = |v: Vec<Thread>| v.iter().map(|t| t.id).collect::<Vec<_>>();
        assert_eq!(ids(s.list_threads(10, 0).unwrap()), [a.id, c.id, b.id]);
        assert_eq!(ids(s.list_threads(1, 1).unwrap()), [c.id]);
        assert!(s.list_threads(10, 5).unwrap().is_empty());
    }

    #[test]
    fn rename_and_delete_report_existence() {
        let (s, id) = store_with(&["paris trip"]);
        assert!(s.rename_thread(id, "Paris").unwrap());
        assert_eq!(s.thread(id).unwrap().unwrap().0.title, "Paris");
        assert!(!s.rename_thread(id + 1, "x").unwrap());
        assert!(s.delete_thread(id).unwrap());
        assert!(!s.delete_thread(id).unwrap());
        assert!(s.thread(id).unwrap().is_none());
        let n: i64 = s
            .conn
            .query_row("SELECT count(*) FROM messages", [], |r| r.get(0))
            .unwrap();
        assert_eq!(n, 0, "messages cascade");
        assert!(s.search("paris").unwrap().is_empty(), "fts cleaned");
    }

    #[test]
    fn search_finds_prefix_and_marks_snippet() {
        let (s, id) = store_with(&["Book a hotel in Paris for May", "nothing here"]);
        let h = s.search("pari").unwrap();
        assert_eq!(h.len(), 1);
        assert_eq!((h[0].thread_id, h[0].thread_title.as_str()), (id, "Trip"));
        assert!(
            h[0].snippet.contains("\u{2}Paris\u{3}"),
            "{:?}",
            h[0].snippet
        );
        assert_eq!(s.search("hotel may").unwrap().len(), 1, "words ANDed");
        assert!(s.search("hotel london").unwrap().is_empty());
    }

    #[test]
    fn search_handles_accents_and_hostile_input() {
        let (s, _) = store_with(&["Rendez-vous au café à midi", "say \"hi\" AND bye"]);
        assert_eq!(s.search("cafe").unwrap().len(), 1, "diacritics folded");
        for q in ["\"", "AND", "NEAR(", "*", "a\"b OR", "-", "  "] {
            s.search(q).unwrap_or_else(|e| panic!("{q:?}: {e}"));
        }
        assert!(s.search("").unwrap().is_empty());
        assert_eq!(s.search("\"hi\"").unwrap().len(), 1);
    }

    #[test]
    fn search_works_for_arabic() {
        let (s, _) = store_with(&["مرحبا بالعالم"]);
        assert_eq!(s.search("مرحبا").unwrap().len(), 1);
    }

    #[test]
    fn wipe_all_removes_everything_from_the_file() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("history.db");
        let s = Store::open(&p).unwrap();
        let t = s.new_thread("Secret", "m").unwrap();
        for _ in 0..50 {
            s.add_message(t.id, "user", "zebrapassword42", &json!([]))
                .unwrap();
        }
        s.wipe_all().unwrap();
        assert!(s.list_threads(10, 0).unwrap().is_empty());
        assert!(s.search("zebrapassword42").unwrap().is_empty());
        drop(s);
        let raw = std::fs::read(&p).unwrap();
        let needle = b"zebrapassword42";
        assert!(!raw.windows(needle.len()).any(|w| w == needle));
        // Store still usable after wipe.
        let s = Store::open(&p).unwrap();
        let t = s.new_thread("New", "m").unwrap();
        s.add_message(t.id, "user", "fresh", &json!([])).unwrap();
        assert_eq!(s.search("fresh").unwrap().len(), 1);
    }

    #[test]
    fn fts_query_quotes_words() {
        assert_eq!(fts_query("a \"b"), Some("\"a\"* \"\"\"b\"*".into()));
        assert_eq!(fts_query(" \t"), None);
    }
}
