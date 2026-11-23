use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Corner {
    TopLeft,
    TopRight,
    BottomLeft,
    #[default]
    BottomRight,
}

use std::io;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub dock: Corner,
    pub show_pebble: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            dock: Corner::BottomRight,
            show_pebble: true,
        }
    }
}

/// `%APPDATA%\Teko\settings.json`.
pub fn default_path() -> PathBuf {
    let base = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| ".".into());
    base.join("Teko").join("settings.json")
}

/// Never fails: a missing file gives defaults; an unreadable or corrupt file is kept as
/// `.json.bak` (raw bytes) and defaults are used, so the next save cannot destroy it.
pub fn load(path: &Path) -> Settings {
    let bytes = match std::fs::read(path) {
        Ok(b) => b,
        Err(_) => return Settings::default(),
    };
    let parsed = std::str::from_utf8(&bytes)
        .ok()
        // Notepad may save with a UTF-8 BOM; serde_json rejects it.
        .and_then(|t| serde_json::from_str(t.trim_start_matches('\u{feff}')).ok());
    parsed.unwrap_or_else(|| {
        let _ = std::fs::write(path.with_extension("json.bak"), &bytes);
        Settings::default()
    })
}

/// Atomic: writes a temp file, then renames it, so a crash never leaves a half-written file.
pub fn save(path: &Path, s: &Settings) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, serde_json::to_vec_pretty(s)?)?;
    std::fs::rename(&tmp, path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn missing_file_gives_defaults() {
        let d = tempfile::tempdir().unwrap();
        let s = load(&d.path().join("settings.json"));
        assert_eq!(s, Settings::default());
        assert_eq!(s.dock, Corner::BottomRight);
        assert!(s.show_pebble);
    }

    #[test]
    fn save_then_load_round_trips() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("sub").join("settings.json");
        let s = Settings {
            dock: Corner::TopLeft,
            show_pebble: false,
        };
        save(&p, &s).unwrap();
        assert_eq!(load(&p), s);
    }

    #[test]
    fn corrupt_file_is_backed_up_and_defaults_used() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("settings.json");
        fs::write(&p, "{ not json").unwrap();
        assert_eq!(load(&p), Settings::default());
        assert_eq!(
            fs::read_to_string(p.with_extension("json.bak")).unwrap(),
            "{ not json"
        );
    }

    #[test]
    fn unknown_and_missing_fields_tolerated() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("settings.json");
        fs::write(&p, r#"{"dock":"top_right","future_field":1}"#).unwrap();
        let s = load(&p);
        assert_eq!(s.dock, Corner::TopRight);
        assert!(s.show_pebble);
    }

    #[test]
    fn bom_prefixed_file_still_loads() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("settings.json");
        fs::write(&p, "\u{feff}{\"dock\":\"top_left\"}").unwrap();
        assert_eq!(load(&p).dock, Corner::TopLeft);
    }

    #[test]
    fn utf16_file_is_backed_up_raw() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("settings.json");
        let utf16 = [0xFF, 0xFE, b'{', 0, b'}', 0]; // Notepad "Unicode"
        fs::write(&p, utf16).unwrap();
        assert_eq!(load(&p), Settings::default());
        assert_eq!(fs::read(p.with_extension("json.bak")).unwrap(), utf16);
    }

    #[test]
    fn second_save_overwrites_first() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("settings.json");
        save(&p, &Settings::default()).unwrap();
        let s = Settings {
            dock: Corner::TopRight,
            show_pebble: false,
        };
        save(&p, &s).unwrap();
        assert_eq!(load(&p), s);
    }

    #[test]
    fn save_leaves_no_temp_file() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("settings.json");
        save(&p, &Settings::default()).unwrap();
        assert!(!p.with_extension("json.tmp").exists());
    }
}
