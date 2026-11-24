use crate::actions::ActionsConfig;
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

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub dock: Corner,
    pub show_pebble: bool,
    /// Global shortcut, e.g. "Ctrl+Shift+Space".
    pub shortcut: String,
    pub chat_shortcut: String,
    pub speak_shortcut: String,
    pub translate_shortcut: String,
    /// AI provider: gemini, anthropic, openai or ollama. Its key lives in Credential Manager.
    pub provider: String,
    /// Empty: the provider's default model.
    pub model: String,
    /// UI language code: en, fr, ar, es or de.
    pub ui_lang: String,
    /// Close the bubble this many seconds after an answer when nothing is going on; 0 is never.
    pub auto_close_secs: u32,
    /// Changes to the built-in actions and the user's own (Settings > Actions).
    pub actions: ActionsConfig,
    /// Rewrite tone: default, formal, casual or short.
    pub rewrite_tone: String,
    /// Where Translate goes: a language name or code; empty is the UI language.
    pub translate_target: String,
    /// Microphone id from Windows; empty is the default microphone.
    pub mic: String,
    pub tts_voice: String,
    pub tts_speed: f64,
    pub read_answers: bool,
    /// Write a crash report when Teko panics and offer to send it next start. Off by default.
    pub crash_reports: bool,
    /// Set by the last onboarding step. An older settings file lacks it, so it shows once.
    pub onboarded: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            dock: Corner::BottomRight,
            show_pebble: true,
            shortcut: crate::shortcut::DEFAULT.into(),
            chat_shortcut: "Alt+Q".into(),
            speak_shortcut: "Ctrl+Alt+R".into(),
            translate_shortcut: "Ctrl+Alt+T".into(),
            provider: "gemini".into(),
            model: String::new(),
            ui_lang: "en".into(),
            auto_close_secs: 0,
            actions: ActionsConfig::default(),
            rewrite_tone: "default".into(),
            translate_target: String::new(),
            mic: String::new(),
            tts_voice: String::new(),
            tts_speed: 1.0,
            read_answers: false,
            crash_reports: false,
            onboarded: false,
        }
    }
}

impl Settings {
    pub fn shortcuts(&self) -> [&str; 4] {
        [
            &self.shortcut,
            &self.chat_shortcut,
            &self.speak_shortcut,
            &self.translate_shortcut,
        ]
    }
}

/// `%APPDATA%\Teko\settings.json`. Without APPDATA (a broken autostart environment):
/// `%LOCALAPPDATA%`, then `%USERPROFILE%\AppData\Roaming`, then the temp dir. Never the CWD,
/// which is System32 under autostart.
pub fn default_path() -> PathBuf {
    base_dir(|k| std::env::var_os(k))
        .join("Teko")
        .join("settings.json")
}

fn base_dir(var: impl Fn(&str) -> Option<std::ffi::OsString>) -> PathBuf {
    let set = |k: &str| var(k).filter(|v| !v.is_empty()).map(PathBuf::from);
    set("APPDATA")
        .or_else(|| set("LOCALAPPDATA"))
        .or_else(|| set("USERPROFILE").map(|p| p.join("AppData").join("Roaming")))
        .unwrap_or_else(std::env::temp_dir)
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

    fn env<'a>(
        pairs: &'a [(&'a str, &'a str)],
    ) -> impl Fn(&str) -> Option<std::ffi::OsString> + 'a {
        move |k| pairs.iter().find(|(n, _)| *n == k).map(|(_, v)| v.into())
    }

    #[test]
    fn speech_preferences_round_trip() {
        let s = Settings {
            tts_voice: "installed-voice".into(),
            tts_speed: 1.5,
            read_answers: true,
            ..Default::default()
        };
        let saved = serde_json::to_string(&s).unwrap();
        assert_eq!(serde_json::from_str::<Settings>(&saved).unwrap(), s);
    }

    #[test]
    fn base_dir_prefers_appdata() {
        let e = [("APPDATA", r"C:\a"), ("LOCALAPPDATA", r"C:\l")];
        assert_eq!(base_dir(env(&e)), PathBuf::from(r"C:\a"));
    }

    #[test]
    fn base_dir_falls_back_to_localappdata_then_profile() {
        let e = [("APPDATA", ""), ("LOCALAPPDATA", r"C:\l")];
        assert_eq!(base_dir(env(&e)), PathBuf::from(r"C:\l"));
        let e = [("USERPROFILE", r"C:\Users\u")];
        assert_eq!(
            base_dir(env(&e)),
            PathBuf::from(r"C:\Users\u\AppData\Roaming")
        );
    }

    #[test]
    fn base_dir_never_uses_cwd() {
        let b = base_dir(env(&[]));
        assert!(b.is_absolute(), "{b:?}");
    }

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
            ..Default::default()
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
        assert_eq!(
            s.shortcuts(),
            ["Ctrl+Shift+Space", "Alt+Q", "Ctrl+Alt+R", "Ctrl+Alt+T"]
        );
        assert_eq!((s.provider.as_str(), s.model.as_str()), ("gemini", ""));
        assert_eq!(s.ui_lang, "en");
        assert_eq!(s.tts_voice, "");
        assert_eq!(s.tts_speed, 1.0);
        assert!(!s.read_answers);
    }

    #[test]
    fn no_key_field_is_ever_written() {
        let json = serde_json::to_string(&Settings::default()).unwrap();
        assert!(!json.contains("key\""), "{json}");
    }

    #[test]
    fn custom_shortcut_round_trips() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("settings.json");
        let s = Settings {
            shortcut: "Alt+Q".into(),
            ..Default::default()
        };
        save(&p, &s).unwrap();
        assert_eq!(load(&p).shortcut, "Alt+Q");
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
            ..Default::default()
        };
        save(&p, &s).unwrap();
        assert_eq!(load(&p), s);
    }

    #[test]
    fn file_without_onboarded_means_not_onboarded() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("settings.json");
        std::fs::write(&p, r#"{"provider":"openai","ui_lang":"fr"}"#).unwrap();
        let s = load(&p);
        assert!(!s.onboarded);
        assert_eq!(s.provider, "openai");
    }

    #[test]
    fn save_leaves_no_temp_file() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("settings.json");
        save(&p, &Settings::default()).unwrap();
        assert!(!p.with_extension("json.tmp").exists());
    }
}
