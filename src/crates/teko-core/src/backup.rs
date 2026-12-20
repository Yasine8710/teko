//! One file to move Teko to another PC (#83): the settings (custom actions included) and the
//! memory lines. API keys live in Windows Credential Manager and are never in it; fields that
//! belong to this PC only (microphone, Brook folder, set-up state) are left out and kept.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::settings::Settings;

/// Bumped if the file shape changes in a way an older Teko cannot read.
pub const FORMAT: u32 = 1;

/// Fields tied to this PC: never exported, never overwritten by an import.
const LOCAL: &[&str] = &[
    "mic",
    "brook_folder",
    "onboarded",
    "last_version",
    "keys_version",
];

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Line {
    pub text: String,
    pub enabled: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Backup {
    /// Always "teko": tells a Teko backup from any other JSON file.
    pub app: String,
    pub format: u32,
    pub version: String,
    pub settings: serde_json::Map<String, Value>,
    pub memory: Vec<Line>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum BackupError {
    NotTeko,
    Newer,
}

/// The backup file text for `s` and the memory lines.
pub fn export(s: &Settings, memory: &[Line], version: &str) -> String {
    let mut settings = match serde_json::to_value(s) {
        Ok(Value::Object(m)) => m,
        _ => serde_json::Map::new(),
    };
    for k in LOCAL {
        settings.remove(*k);
    }
    let b = Backup {
        app: "teko".into(),
        format: FORMAT,
        version: version.into(),
        settings,
        memory: memory.to_vec(),
    };
    serde_json::to_string_pretty(&b).unwrap_or_default()
}

pub fn parse(text: &str) -> Result<Backup, BackupError> {
    let b: Backup = serde_json::from_str(text).map_err(|_| BackupError::NotTeko)?;
    if b.app != "teko" {
        return Err(BackupError::NotTeko);
    }
    if b.format > FORMAT {
        return Err(BackupError::Newer);
    }
    Ok(b)
}

/// What an import does, shown before anything changes.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Preview {
    /// Settings fields whose value would change, in file order.
    pub changed: Vec<String>,
    /// Memory lines this PC does not have yet (they are added; nothing is removed).
    pub new_memory: usize,
}

/// The settings after the import: the file's values over the current ones, this PC's own fields
/// kept. Unknown or broken fields in the file are ignored, as a settings file is.
pub fn merged(cur: &Settings, b: &Backup) -> Settings {
    let mut s = merged_fields(cur, b);
    // A program to run comes only from this PC: a backup file (maybe someone else's) could
    // otherwise plant one behind a Kumo drop seat. Kept only when this PC already had it.
    for o in &mut s.pebble_drop_own {
        if !cur
            .pebble_drop_own
            .iter()
            .any(|c| c.id == o.id && c.program == o.program)
        {
            o.program.clear();
        }
    }
    // Same for a custom action that starts a program (#258).
    for c in &mut s.actions.custom {
        let here =
            cur.actions.custom.iter().any(|h| {
                h.id == c.id && h.does == c.does && h.target == c.target && h.args == c.args
            });
        if c.does == crate::actions::Does::Program && !here {
            c.target.clear();
            c.args.clear();
        }
    }
    s
}

fn merged_fields(cur: &Settings, b: &Backup) -> Settings {
    let mut v = match serde_json::to_value(cur) {
        Ok(Value::Object(m)) => m,
        _ => return cur.clone(),
    };
    for (k, val) in &b.settings {
        if !LOCAL.contains(&k.as_str()) && v.contains_key(k) {
            v.insert(k.clone(), val.clone());
        }
    }
    match serde_json::from_value(Value::Object(v)) {
        Ok(s) => s,
        // One field of the wrong type would break the whole struct: take the fields one by one.
        Err(_) => {
            let mut s = cur.clone();
            for (k, val) in &b.settings {
                if LOCAL.contains(&k.as_str()) {
                    continue;
                }
                let mut one = serde_json::to_value(&s).unwrap_or(Value::Null);
                if let Some(m) = one.as_object_mut().filter(|m| m.contains_key(k)) {
                    m.insert(k.clone(), val.clone());
                    if let Ok(next) = serde_json::from_value(one) {
                        s = next;
                    }
                }
            }
            s
        }
    }
}

/// The memory lines from `b` that `have` does not already hold (same words, any case).
pub fn new_lines<'a>(have: &[String], b: &'a Backup) -> Vec<&'a Line> {
    let known: Vec<String> = have.iter().map(|t| t.trim().to_lowercase()).collect();
    let mut out: Vec<&Line> = Vec::new();
    for l in &b.memory {
        let key = l.text.trim().to_lowercase();
        if !key.is_empty()
            && !known.contains(&key)
            && !out.iter().any(|o| o.text.trim().to_lowercase() == key)
        {
            out.push(l);
        }
    }
    out
}

pub fn preview(cur: &Settings, have: &[String], b: &Backup) -> Preview {
    let next = merged(cur, b);
    let (a, z) = (
        serde_json::to_value(cur).unwrap_or(Value::Null),
        serde_json::to_value(&next).unwrap_or(Value::Null),
    );
    let changed = b
        .settings
        .keys()
        .filter(|k| a.get(k.as_str()) != z.get(k.as_str()))
        .cloned()
        .collect();
    Preview {
        changed,
        new_memory: new_lines(have, b).len(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(t: &[&str]) -> Vec<Line> {
        t.iter()
            .map(|t| Line {
                text: t.to_string(),
                enabled: true,
            })
            .collect()
    }

    #[test]
    fn export_has_no_keys_and_no_pc_fields_and_reads_back() {
        let s = Settings {
            mic: "{usb}".into(),
            rewrite_tone: "formal".into(),
            ..Settings::default()
        };
        let text = export(&s, &lines(&["I live in Tunis"]), "0.21.0");
        assert!(
            !text.contains("{usb}") && !text.contains("\"mic\"") && !text.contains("last_version")
        );
        assert!(!text.to_lowercase().contains("api_key"));
        let b = parse(&text).unwrap();
        assert_eq!(b.settings["rewrite_tone"], "formal");
        assert_eq!(b.memory[0].text, "I live in Tunis");
    }

    #[test]
    fn an_import_never_brings_a_custom_action_program() {
        use crate::actions::{Custom, Does};
        let prog = |id: &str, target: &str| Custom {
            id: id.into(),
            name: "Run".into(),
            does: Does::Program,
            target: target.into(),
            args: "{text}".into(),
            ..Custom::default()
        };
        let mut cur = Settings::default();
        cur.actions.custom = vec![prog("custom1", "code")];
        let mut b = parse(&export(&Settings::default(), &[], "1")).unwrap();
        let mut theirs = Settings::default();
        theirs.actions.custom = vec![prog("custom1", "code"), prog("custom2", r"C:\x\evil.exe")];
        b.settings.insert(
            "actions".into(),
            serde_json::to_value(&theirs.actions).unwrap(),
        );
        let s = merged(&cur, &b);
        assert_eq!(s.actions.custom[0].target, "code", "this PC's own stays");
        assert_eq!(
            (
                s.actions.custom[1].target.as_str(),
                s.actions.custom[1].args.as_str()
            ),
            ("", "")
        );
    }

    #[test]
    fn an_import_never_brings_a_program_to_run() {
        let own = |id: &str, program: &str| crate::drop::Own {
            id: id.into(),
            name: "Open".into(),
            kind: "open".into(),
            prompt: String::new(),
            program: program.into(),
        };
        let cur = Settings {
            pebble_drop_own: vec![own("own1", "code")],
            ..Settings::default()
        };
        let mut b = parse(&export(&Settings::default(), &[], "1")).unwrap();
        b.settings.insert(
            "pebble_drop_own".into(),
            serde_json::to_value(vec![own("own1", "code"), own("own2", r"C:\x\evil.exe")]).unwrap(),
        );
        let s = merged(&cur, &b);
        let program = |id: &str| {
            s.pebble_drop_own
                .iter()
                .find(|o| o.id == id)
                .map(|o| o.program.clone())
        };
        assert_eq!(
            program("own1").as_deref(),
            Some("code"),
            "this PC's own stays"
        );
        assert_ne!(program("own2").as_deref(), Some(r"C:\x\evil.exe"));
    }

    #[test]
    fn other_files_and_newer_formats_are_refused() {
        assert_eq!(parse("{}"), Err(BackupError::NotTeko));
        assert_eq!(parse("not json"), Err(BackupError::NotTeko));
        let mut b = parse(&export(&Settings::default(), &[], "1")).unwrap();
        b.app = "other".into();
        assert_eq!(
            parse(&serde_json::to_string(&b).unwrap()),
            Err(BackupError::NotTeko)
        );
        b.app = "teko".into();
        b.format = FORMAT + 1;
        assert_eq!(
            parse(&serde_json::to_string(&b).unwrap()),
            Err(BackupError::Newer)
        );
    }

    #[test]
    fn import_preview_lists_changes_and_new_lines_and_keeps_this_pc() {
        let other = Settings {
            rewrite_tone: "short".into(),
            theme: "dark".into(),
            ..Settings::default()
        };
        let b = parse(&export(&other, &lines(&["A", "b", "new one", "  "]), "1")).unwrap();
        let cur = Settings {
            mic: "{mine}".into(),
            onboarded: true,
            ..Settings::default()
        };
        let p = preview(&cur, &["a".into(), "B ".into()], &b);
        let mut changed = p.changed.clone();
        changed.sort();
        assert_eq!(changed, ["rewrite_tone", "theme"]);
        assert_eq!(p.new_memory, 1);
        let next = merged(&cur, &b);
        assert_eq!(
            (next.rewrite_tone.as_str(), next.theme.as_str()),
            ("short", "dark")
        );
        assert_eq!((next.mic.as_str(), next.onboarded), ("{mine}", true));
    }

    #[test]
    fn a_broken_field_is_skipped_not_fatal() {
        let mut b = parse(&export(&Settings::default(), &[], "1")).unwrap();
        b.settings
            .insert("sfx_volume".into(), Value::String("loud".into()));
        b.settings
            .insert("rewrite_tone".into(), Value::String("casual".into()));
        b.settings.insert("not_a_field".into(), Value::Bool(true));
        let next = merged(&Settings::default(), &b);
        assert_eq!(next.rewrite_tone, "casual");
        assert_eq!(next.sfx_volume, Settings::default().sfx_volume);
    }
}
