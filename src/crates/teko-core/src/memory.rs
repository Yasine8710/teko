//! What Pebble remembers: short lines the person added (a tone, a name, a signature, a spelling),
//! kept in their own SQLite file. A few relevant lines go inside a prompt when the setting is on;
//! nothing else leaves the PC. Relevance is a small word match, capped, so it can be tested.

use crate::spoken::fold;
pub use rusqlite::Result;
use rusqlite::{params, Connection};
use std::path::{Path, PathBuf};

/// Longest stored line (characters).
pub const MAX_TEXT: usize = 240;
/// Most lines that go into one prompt.
pub const MAX_USED: usize = 3;
/// Words shorter than this carry no meaning for matching ("the", "de", "und").
const MIN_WORD: usize = 4;
/// Words match on this many leading letters, so "emails" finds "email" and "écrire" finds "écris".
const STEM: usize = 5;

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct Item {
    pub id: i64,
    pub text: String,
    pub enabled: bool,
    pub uses: i64,
}

pub fn default_path() -> PathBuf {
    crate::settings::default_path().with_file_name("memory.db")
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
        // secure_delete: a deleted line is overwritten in the file, not just unlinked.
        conn.execute_batch(
            "PRAGMA secure_delete = ON;
             CREATE TABLE IF NOT EXISTS memory (
                 id      INTEGER PRIMARY KEY,
                 text    TEXT NOT NULL,
                 enabled INTEGER NOT NULL DEFAULT 1,
                 uses    INTEGER NOT NULL DEFAULT 0
             );",
        )?;
        Ok(Self { conn })
    }

    /// Adds a line (trimmed, cut to MAX_TEXT). None for an empty line.
    pub fn add(&self, text: &str) -> Result<Option<Item>> {
        let text = clip(text);
        if text.is_empty() {
            return Ok(None);
        }
        self.conn
            .execute("INSERT INTO memory (text) VALUES (?1)", [&text])?;
        Ok(Some(Item {
            id: self.conn.last_insert_rowid(),
            text,
            enabled: true,
            uses: 0,
        }))
    }

    pub fn list(&self) -> Result<Vec<Item>> {
        let mut st = self
            .conn
            .prepare("SELECT id, text, enabled, uses FROM memory ORDER BY id DESC")?;
        let rows = st.query_map([], |r| {
            Ok(Item {
                id: r.get(0)?,
                text: r.get(1)?,
                enabled: r.get::<_, i64>(2)? != 0,
                uses: r.get(3)?,
            })
        })?;
        rows.collect()
    }

    /// Changes a line's text; false when it is empty or gone.
    pub fn update(&self, id: i64, text: &str) -> Result<bool> {
        let text = clip(text);
        if text.is_empty() {
            return Ok(false);
        }
        Ok(self.conn.execute(
            "UPDATE memory SET text = ?1 WHERE id = ?2",
            params![text, id],
        )? > 0)
    }

    pub fn set_enabled(&self, id: i64, on: bool) -> Result<bool> {
        Ok(self.conn.execute(
            "UPDATE memory SET enabled = ?1 WHERE id = ?2",
            params![on as i64, id],
        )? > 0)
    }

    pub fn delete(&self, id: i64) -> Result<bool> {
        Ok(self
            .conn
            .execute("DELETE FROM memory WHERE id = ?1", [id])?
            > 0)
    }

    /// Deletes every line, then VACUUMs so the text leaves the file.
    pub fn wipe_all(&self) -> Result<()> {
        self.conn.execute_batch("DELETE FROM memory; VACUUM;")
    }

    pub fn record_use(&self, ids: &[i64]) -> Result<()> {
        for id in ids {
            self.conn
                .execute("UPDATE memory SET uses = uses + 1 WHERE id = ?1", [id])?;
        }
        Ok(())
    }
}

fn clip(text: &str) -> String {
    text.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(MAX_TEXT)
        .collect()
}

fn stems(text: &str) -> Vec<String> {
    fold(text)
        .split_whitespace()
        .filter(|w| w.chars().count() >= MIN_WORD)
        .map(|w| w.chars().take(STEM).collect())
        .collect()
}

/// The enabled lines that share words with `query`, best first, at most MAX_USED. A line that
/// shares nothing is never sent: memory must not leak into unrelated prompts.
pub fn pick<'a>(items: &'a [Item], query: &str) -> Vec<&'a Item> {
    let q = stems(query);
    let mut scored: Vec<(usize, &Item)> = items
        .iter()
        .filter(|i| i.enabled)
        .map(|i| {
            let mut own = stems(&i.text);
            own.sort();
            own.dedup();
            (own.iter().filter(|s| q.contains(s)).count(), i)
        })
        .filter(|(n, _)| *n > 0)
        .collect();
    scored.sort_by(|a, b| b.0.cmp(&a.0).then(b.1.id.cmp(&a.1.id)));
    scored.into_iter().take(MAX_USED).map(|(_, i)| i).collect()
}

/// The paragraph added to the system prompt for the picked lines.
pub fn prompt_block(picked: &[&Item]) -> String {
    if picked.is_empty() {
        return String::new();
    }
    let mut s = String::from(
        "\n\nThings the user asked you to remember (apply them only where they fit the task):",
    );
    for i in picked {
        s.push_str("\n- ");
        s.push_str(&i.text);
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(id: i64, text: &str, enabled: bool) -> Item {
        Item {
            id,
            text: text.into(),
            enabled,
            uses: 0,
        }
    }

    #[test]
    fn picks_only_related_lines() {
        let items = [
            item(1, "I sign emails \"Best, Yassine\"", true),
            item(2, "Use British spelling (colour, organise)", true),
            item(3, "My manager is Sara Dupont", true),
        ];
        let got: Vec<i64> = pick(&items, "Write an email to Sara")
            .iter()
            .map(|i| i.id)
            .collect();
        assert_eq!(
            got,
            vec![3, 1],
            "email finds emails, Sara finds the manager; newest first on a tie"
        );
        assert!(pick(&items, "what is the capital of France").is_empty());
        let got: Vec<i64> = pick(&items, "email my manager Sara")
            .iter()
            .map(|i| i.id)
            .collect();
        assert_eq!(got, vec![3, 1], "more shared words first");
        let got: Vec<i64> = pick(&items, "email to Bob").iter().map(|i| i.id).collect();
        assert_eq!(got, vec![1]);
    }

    #[test]
    fn paused_lines_are_never_picked() {
        let items = [item(1, "I sign emails Best", false)];
        assert!(pick(&items, "write an email").is_empty());
    }

    #[test]
    fn at_most_three_lines() {
        let items: Vec<Item> = (1..=6)
            .map(|i| item(i, "formal tone always", true))
            .collect();
        assert_eq!(pick(&items, "make this formal tone").len(), MAX_USED);
    }

    #[test]
    fn matching_ignores_accents_case_and_other_languages() {
        let items = [
            item(1, "Je signe mes e-mails « Cordialement »", true),
            item(2, "Schreibe förmlich", true),
        ];
        assert_eq!(
            pick(&items, "ÉCRIS un MAIL").len(),
            0,
            "mail is not mails: a known limit, no guessing"
        );
        assert_eq!(pick(&items, "signe ce message").len(), 1);
        assert_eq!(pick(&items, "FÖRMLICH bitte").len(), 1);
    }

    #[test]
    fn block_lists_lines() {
        let a = item(1, "Sign as Yassine", true);
        assert_eq!(prompt_block(&[]), "");
        assert!(prompt_block(&[&a]).ends_with("\n- Sign as Yassine"));
    }

    #[test]
    fn add_edit_pause_delete() {
        let s = Store::memory().unwrap();
        assert!(s.add("   ").unwrap().is_none());
        let a = s.add("  use   British spelling ").unwrap().unwrap();
        assert_eq!(a.text, "use British spelling");
        let long = s.add(&"x".repeat(1000)).unwrap().unwrap();
        assert_eq!(long.text.chars().count(), MAX_TEXT);
        assert!(s.update(a.id, "use American spelling").unwrap());
        assert!(!s.update(a.id, "  ").unwrap());
        assert!(s.set_enabled(a.id, false).unwrap());
        s.record_use(&[a.id, a.id]).unwrap();
        let all = s.list().unwrap();
        assert_eq!(all[1].text, "use American spelling");
        assert!(!all[1].enabled);
        assert_eq!(all[1].uses, 2);
        assert!(s.delete(long.id).unwrap());
        assert!(!s.delete(long.id).unwrap());
        assert_eq!(s.list().unwrap().len(), 1);
    }

    #[test]
    fn wipe_removes_the_text_from_the_file() {
        let dir = std::env::temp_dir().join(format!("teko-mem-{}", std::process::id()));
        let path = dir.join("memory.db");
        let s = Store::open(&path).unwrap();
        s.add("a-secret-signature-line-zq9").unwrap();
        s.wipe_all().unwrap();
        drop(s);
        let bytes = std::fs::read(&path).unwrap();
        let needle = b"a-secret-signature-line-zq9";
        assert!(!bytes.windows(needle.len()).any(|w| w == needle));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
