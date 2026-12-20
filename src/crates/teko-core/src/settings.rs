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

/// Who reads answers aloud: the chosen AI provider's voice (Windows voices when it has none, or
/// fails) or always the installed Windows voices.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VoiceEngine {
    #[default]
    Provider,
    Windows,
}

use std::io;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub dock: Corner,
    pub show_pebble: bool,
    /// Global shortcut, e.g. "Ctrl+Alt+Space".
    pub shortcut: String,
    pub chat_shortcut: String,
    pub speak_shortcut: String,
    /// The read-aloud and translate shortcuts are held only when switched on (off by default).
    pub speak_shortcut_on: bool,
    pub translate_shortcut: String,
    pub translate_shortcut_on: bool,
    /// Voice command: press, say what to do, Pebble does it.
    pub command_shortcut: String,
    pub command_enabled: bool,
    /// Finder: describe a file, Pebble finds it.
    pub find_shortcut: String,
    pub find_enabled: bool,
    /// Relevant remembered lines go inside prompts (Settings > Memory).
    pub memory_enabled: bool,
    /// Keep text copies in a local clipboard history, searchable in Finder (#85). Off by default.
    pub clip_history: bool,
    /// "light", "dark", or "system" (follows Windows, live).
    pub theme: String,
    /// The Screenshot action also saves a file in Pictures\Teko (it always copies to the clipboard).
    pub screenshot_save: bool,
    /// Brook: where downloads go; empty is the Downloads folder.
    pub brook_folder: String,
    /// Brook: parallel connections per download, 1 to 16.
    pub brook_connections: u32,
    /// Brook: speed limit in KB/s for each download; 0 is none.
    pub brook_limit_kbps: u64,
    /// When downloads put off with "Tonight" start, "HH:MM" local (#126).
    pub brook_night_at: String,
    /// Brook: offer a download when a link to a file is copied.
    pub brook_watch_clipboard: bool,
    /// Brook: opens the card to type or paste a link.
    pub brook_shortcut: String,
    pub brook_shortcut_on: bool,
    /// Dictation: hold it, speak, and the words are typed into the app that has the cursor.
    pub dictate_shortcut: String,
    pub dictate_enabled: bool,
    /// AI provider: gemini, anthropic, openai, ollama or compatible. Its key lives in Credential Manager.
    pub provider: String,
    /// Address of the OpenAI-compatible server (llama-server, LM Studio); empty is
    /// http://localhost:8080 (#240).
    pub compatible_url: String,
    /// Empty: the provider's default model.
    pub model: String,
    /// When the provider is busy or out of quota, try the others that have a key, then Ollama.
    pub provider_fallback: bool,
    /// Requests a day the chosen provider allows (from AI Studio); 0 is no warning (#78).
    pub usage_daily_limit: u32,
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
    /// Who turns speech into words: "provider" (Gemini) or "local" (whisper.cpp on this PC, #84).
    pub voice_input: String,
    pub tts_voice: String,
    pub tts_speed: f64,
    pub read_answers: bool,
    /// While a selection is read aloud, a card beside Kumo shows the text and the word being said.
    pub read_along: bool,
    /// Voice command may show the way through a program (Guide).
    pub guide_enabled: bool,
    /// Guide also reads each step aloud.
    pub guide_voice: bool,
    /// How Guide runs: "ask" each time, "click" (the person clicks) or "teko" (Teko presses).
    pub guide_mode: String,
    /// How Guide's step text writes itself in: "stream" (default), "typewriter", "words" or "decode".
    pub guide_text: String,
    /// Provider voice or Windows voices for reading aloud.
    pub voice_engine: VoiceEngine,
    /// The provider's voice name (a Gemini or OpenAI voice); empty or unknown is that provider's default.
    pub provider_voice: String,
    /// Sounds for what the person does with Pebble.
    pub sfx_enabled: bool,
    /// 0 to 100.
    pub sfx_volume: u32,
    /// Write a crash report when Teko panics and offer to send it next start. Off by default.
    pub crash_reports: bool,
    /// Set by the last onboarding step. An older settings file lacks it, so it shows once.
    pub onboarded: bool,
    /// The Teko version that last started; a different one shows "What's new" once (#79).
    pub last_version: String,
    /// How the choice menu is laid out (Settings > Kumo): "ring" or "dial"; anything else, such
    /// as the removed "arc", is the ring.
    pub menu_style: String,
    /// Holding the right mouse button opens the choice menu (#255). Off by default.
    pub menu_right_hold: bool,
    /// How long (ms) the right button is held before the menu opens; see `right_hold_ms`.
    pub menu_hold_ms: u32,
    /// How alive Pebble looks in its corner: a personality, or the person's own switches.
    pub pebble_life: crate::life::LifeConfig,
    /// Which mascot floats beside the text: kumo, pebble, sprout, nova or mochi (anything else is kumo).
    pub pebble_mascot: String,
    /// Kumo catches files dragged onto it (Settings > Kumo). Off by default.
    pub pebble_drop: bool,
    /// How Kumo takes a dropped file in: "mist" or "inhale" (anything else is mist).
    pub pebble_drop_catch: String,
    /// The actions in the ring, in order, at most `drop::MAX_RING` (see `drop::Action`).
    pub pebble_drop_actions: Vec<String>,
    /// Seconds Shred waits before deleting for good; 0 deletes at once.
    pub pebble_drop_undo: u32,
    /// The person's own ring actions (Ask AI or Open with), referenced from `pebble_drop_actions`.
    pub pebble_drop_own: Vec<crate::drop::Own>,
    /// New names for built-in ring actions (id -> name); missing means the translated name.
    pub pebble_drop_names: std::collections::BTreeMap<String, String>,
    /// One folder Tidy up moves everything to; empty sorts by file type.
    pub pebble_drop_tidy_to: String,
    /// 0 for a file written before Orbit's shortcuts were adopted; `load` migrates it once.
    #[serde(default = "no_keys_version")]
    pub keys_version: u32,
}

fn no_keys_version() -> u32 {
    0
}

/// Bumped when the shortcut defaults change.
pub const KEYS_VERSION: u32 = 2;
/// Chat's default before 0.57: Alt+Q is the menu key of many apps (Office's Tell Me).
const OLD_CHAT: &str = "Alt+Q";
const CHAT: &str = "Ctrl+Alt+Q";

impl Default for Settings {
    fn default() -> Self {
        Self {
            dock: Corner::BottomRight,
            show_pebble: true,
            shortcut: crate::shortcut::DEFAULT.into(),
            chat_shortcut: CHAT.into(),
            speak_shortcut: "Ctrl+Alt+R".into(),
            speak_shortcut_on: false,
            translate_shortcut: "Ctrl+Alt+T".into(),
            translate_shortcut_on: false,
            command_shortcut: "Ctrl+Alt+G".into(),
            command_enabled: true,
            find_shortcut: "Ctrl+Alt+F".into(),
            find_enabled: true,
            memory_enabled: true,
            clip_history: false,
            theme: "system".into(),
            screenshot_save: false,
            brook_folder: String::new(),
            brook_connections: 8,
            brook_limit_kbps: 0,
            brook_night_at: "01:00".into(),
            brook_watch_clipboard: false,
            brook_shortcut: "Ctrl+Alt+J".into(),
            brook_shortcut_on: false,
            dictate_shortcut: "Ctrl+Alt+M".into(),
            dictate_enabled: false,
            provider: "gemini".into(),
            model: String::new(),
            provider_fallback: true,
            compatible_url: String::new(),
            usage_daily_limit: 0,
            ui_lang: "en".into(),
            auto_close_secs: 0,
            actions: ActionsConfig::default(),
            rewrite_tone: "default".into(),
            translate_target: String::new(),
            mic: String::new(),
            voice_input: "provider".into(),
            tts_voice: String::new(),
            tts_speed: 1.0,
            read_answers: false,
            read_along: false,
            guide_enabled: true,
            guide_voice: false,
            guide_mode: "ask".into(),
            guide_text: "stream".into(),
            voice_engine: VoiceEngine::Provider,
            provider_voice: String::new(),
            sfx_enabled: true,
            sfx_volume: 60,
            crash_reports: false,
            onboarded: false,
            last_version: String::new(),
            menu_style: "ring".into(),
            menu_right_hold: false,
            menu_hold_ms: 400,
            pebble_life: crate::life::LifeConfig::default(),
            pebble_mascot: "kumo".into(),
            pebble_drop: false,
            pebble_drop_catch: "mist".into(),
            pebble_drop_actions: crate::drop::DEFAULT_RING
                .iter()
                .map(|a| a.to_string())
                .collect(),
            pebble_drop_undo: 5,
            pebble_drop_own: Vec::new(),
            pebble_drop_names: Default::default(),
            pebble_drop_tidy_to: String::new(),
            keys_version: KEYS_VERSION,
        }
    }
}

/// The order other providers are tried in when the chosen one is busy or out of quota.
const FALLBACK_ORDER: [&str; 4] = ["openai", "anthropic", "gemini", "ollama"];

/// An address Settings accepts for the OpenAI-compatible server: empty (the default) or a plain
/// http(s) address.
pub fn server_url_ok(url: &str) -> bool {
    let u = url.trim();
    u.is_empty()
        || ((u.starts_with("http://") || u.starts_with("https://"))
            && u.len() <= 300
            && !u.chars().any(char::is_whitespace))
}

impl Settings {
    /// Cleans the Kumo drop ring and the person's own actions (`drop::tidy_ring`).
    /// The hook's hold time: 0 when off, else `menu_hold_ms` kept between 200 and 1500 ms.
    pub fn right_hold_ms(&self) -> u32 {
        if self.menu_right_hold {
            self.menu_hold_ms.clamp(200, 1500)
        } else {
            0
        }
    }

    pub fn tidy_drop(&mut self) {
        crate::drop::tidy_ring(
            &mut self.pebble_drop_actions,
            &mut self.pebble_drop_own,
            &mut self.pebble_drop_names,
        );
        self.pebble_drop_tidy_to = self.pebble_drop_tidy_to.trim().to_string();
    }

    /// "What's new" shows on the first start of a new version for someone already set up; a
    /// fresh install gets the tour instead.
    pub fn whats_new_due(&self, current: &str) -> bool {
        self.onboarded && self.last_version != current
    }

    /// Providers to try after `provider` (#77): those with a key, in a fixed order, then Ollama,
    /// which needs none (when it is not running the call fails and is skipped).
    pub fn fallback_providers(&self, mut has_key: impl FnMut(&str) -> bool) -> Vec<&'static str> {
        if !self.provider_fallback {
            return Vec::new();
        }
        FALLBACK_ORDER
            .into_iter()
            .filter(|p| *p != self.provider && (*p == "ollama" || has_key(p)))
            .collect()
    }

    /// The menu is the dial; every other value is the ring.
    pub fn menu_is_dial(&self) -> bool {
        self.menu_style == "dial"
    }

    pub fn shortcuts(&self) -> [&str; 8] {
        [
            &self.shortcut,
            &self.chat_shortcut,
            &self.speak_shortcut,
            &self.translate_shortcut,
            &self.command_shortcut,
            &self.find_shortcut,
            &self.brook_shortcut,
            &self.dictate_shortcut,
        ]
    }

    /// Whether Teko holds this slot's shortcut: a feature that is off leaves its keys to other apps.
    pub fn slot_on(&self, slot: crate::shortcut::Slot) -> bool {
        use crate::shortcut::Slot;
        match slot {
            Slot::Main | Slot::Chat => true,
            Slot::Speak => self.speak_shortcut_on,
            Slot::Translate => self.translate_shortcut_on,
            Slot::Command => self.command_enabled,
            Slot::Find => self.find_enabled,
            Slot::Download => self.brook_shortcut_on,
            Slot::Dictate => self.dictate_enabled,
        }
    }

    /// The shortcuts to register, in slot order: only those whose feature is on.
    pub fn active_shortcuts(&self) -> Vec<(crate::shortcut::Slot, &str)> {
        crate::shortcut::SLOTS
            .into_iter()
            .zip(self.shortcuts())
            .filter(|(slot, _)| self.slot_on(*slot))
            .collect()
    }
}

/// `%APPDATA%\Teko\settings.json`. Without APPDATA (a broken autostart environment):
/// `%LOCALAPPDATA%`, then `%USERPROFILE%\AppData\Roaming`, then the temp dir. Never the CWD,
/// which is System32 under autostart. A portable copy keeps it in `data\` beside teko.exe.
pub fn default_path() -> PathBuf {
    portable_dir()
        .unwrap_or_else(|| base_dir(|k| std::env::var_os(k)).join("Teko"))
        .join("settings.json")
}

/// The file beside teko.exe that marks the portable zip (#267).
pub const PORTABLE_MARKER: &str = "portable.txt";

/// The portable copy's data folder (`data\` beside teko.exe), or None for an installed Teko.
pub fn portable_dir() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    portable_in(exe.parent()?)
}

fn portable_in(exe_dir: &Path) -> Option<PathBuf> {
    exe_dir
        .join(PORTABLE_MARKER)
        .is_file()
        .then(|| exe_dir.join("data"))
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
    let mut settings: Settings = parsed.unwrap_or_else(|| {
        let _ = std::fs::write(path.with_extension("json.bak"), &bytes);
        Settings::default()
    });
    if settings.keys_version < 1 && settings.shortcut == crate::shortcut::LEGACY_DEFAULT {
        settings.shortcut = crate::shortcut::DEFAULT.into();
    }
    if settings.keys_version < 2 {
        // Read aloud, translate and Brook held their keys before 0.57: keep them for people who had them.
        settings.speak_shortcut_on = true;
        settings.translate_shortcut_on = true;
        settings.brook_shortcut_on = true;
        let taken = |v: &str| {
            let canon = |x: &str| crate::shortcut::accelerator(x, crate::shortcut::Slot::Chat);
            settings.shortcuts().iter().any(|s| canon(s) == canon(v))
        };
        if settings.chat_shortcut == OLD_CHAT && !taken(CHAT) {
            settings.chat_shortcut = CHAT.into();
        }
    }
    settings.keys_version = settings.keys_version.max(KEYS_VERSION);
    settings.sfx_volume = settings.sfx_volume.min(100);
    settings.tidy_drop();
    settings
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
    #[test]
    fn whats_new_shows_once_per_version_and_not_on_a_fresh_install() {
        let mut s = super::Settings::default();
        assert!(
            !s.whats_new_due("1.0.0"),
            "fresh install: the tour, not the card"
        );
        s.onboarded = true;
        assert!(s.whats_new_due("1.0.0"), "an older file has no version yet");
        s.last_version = "1.0.0".into();
        assert!(!s.whats_new_due("1.0.0"));
        assert!(s.whats_new_due("1.1.0"));
    }

    #[test]
    fn fallback_providers_follow_the_order_and_need_a_key() {
        let s = super::Settings::default(); // gemini, fallback on
        assert_eq!(
            s.fallback_providers(|_| true),
            ["openai", "anthropic", "ollama"]
        );
        assert_eq!(
            s.fallback_providers(|p| p == "anthropic"),
            ["anthropic", "ollama"]
        );
        assert_eq!(s.fallback_providers(|_| false), ["ollama"]);
        let claude = super::Settings {
            provider: "anthropic".into(),
            ..super::Settings::default()
        };
        assert_eq!(
            claude.fallback_providers(|_| true),
            ["openai", "gemini", "ollama"]
        );
        let ollama = super::Settings {
            provider: "ollama".into(),
            ..super::Settings::default()
        };
        assert_eq!(ollama.fallback_providers(|p| p == "gemini"), ["gemini"]);
        let off = super::Settings {
            provider_fallback: false,
            ..super::Settings::default()
        };
        assert!(off.fallback_providers(|_| true).is_empty());
    }

    #[test]
    fn compatible_server_is_never_a_fallback_and_its_address_is_checked() {
        let own = super::Settings {
            provider: "compatible".into(),
            ..super::Settings::default()
        };
        // A local server picked on purpose is never tried behind another provider's back.
        assert_eq!(
            own.fallback_providers(|_| true),
            ["openai", "anthropic", "gemini", "ollama"]
        );
        assert!(!super::Settings::default()
            .fallback_providers(|_| true)
            .contains(&"compatible"));
        for ok in ["", "  ", "http://localhost:8080", "https://box.lan:1234/v1"] {
            assert!(super::server_url_ok(ok), "{ok}");
        }
        for bad in [
            "localhost:8080",
            "ftp://x",
            "http://a b",
            "javascript:alert(1)",
        ] {
            assert!(!super::server_url_ok(bad), "{bad}");
        }
        assert!(!super::server_url_ok(&format!(
            "http://{}",
            "a".repeat(300)
        )));
    }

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
    fn a_marker_beside_the_exe_makes_the_copy_portable() {
        let dir = std::env::temp_dir().join(format!("teko-portable-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(portable_in(&dir), None, "an installed Teko has no marker");
        std::fs::write(dir.join(PORTABLE_MARKER), "x").unwrap();
        assert_eq!(portable_in(&dir), Some(dir.join("data")));
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(portable_dir(), None, "the test binary is not portable");
    }

    #[test]
    fn right_hold_is_off_by_default_and_its_time_stays_sane() {
        let mut s = Settings::default();
        assert_eq!(s.right_hold_ms(), 0);
        s.menu_right_hold = true;
        assert_eq!(s.right_hold_ms(), 400);
        s.menu_hold_ms = 5;
        assert_eq!(s.right_hold_ms(), 200);
        s.menu_hold_ms = 60_000;
        assert_eq!(s.right_hold_ms(), 1500);
        let old: Settings = serde_json::from_str(r#"{"menu_style":"dial"}"#).unwrap();
        assert_eq!(
            (old.menu_right_hold, old.menu_hold_ms),
            (false, 400),
            "older files"
        );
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
            [
                "Ctrl+Alt+Space",
                "Ctrl+Alt+Q",
                "Ctrl+Alt+R",
                "Ctrl+Alt+T",
                "Ctrl+Alt+G",
                "Ctrl+Alt+F",
                "Ctrl+Alt+J",
                "Ctrl+Alt+M",
            ]
        );
        assert_eq!(s.voice_engine, VoiceEngine::Provider);
        assert_eq!((s.sfx_enabled, s.sfx_volume), (true, 60));
        assert_eq!(s.provider_voice, "");
        assert_eq!((s.provider.as_str(), s.model.as_str()), ("gemini", ""));
        assert_eq!(s.ui_lang, "en");
        assert_eq!(s.tts_voice, "");
        assert_eq!(s.tts_speed, 1.0);
        assert!(!s.read_answers);
        assert!(s.guide_enabled && !s.guide_voice);
        assert_eq!(s.guide_mode, "ask");
        assert_eq!(s.guide_text, "stream", "the owner picked Glow stream");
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
    fn an_old_default_shortcut_moves_to_orbits_once() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("settings.json");
        fs::write(&p, r#"{"shortcut":"Ctrl+Shift+Space"}"#).unwrap();
        let s = load(&p);
        assert_eq!(s.shortcut, "Ctrl+Alt+Space");
        assert_eq!(s.keys_version, KEYS_VERSION);
        // chosen again after the move: kept, because the file now carries the version
        save(
            &p,
            &Settings {
                shortcut: "Ctrl+Shift+Space".into(),
                ..s
            },
        )
        .unwrap();
        assert_eq!(load(&p).shortcut, "Ctrl+Shift+Space");
    }

    #[test]
    fn a_chosen_shortcut_survives_the_migration() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("settings.json");
        fs::write(&p, r#"{"shortcut":"Alt+Q","chat_shortcut":"F8"}"#).unwrap();
        let s = load(&p);
        assert_eq!(
            (s.shortcut.as_str(), s.chat_shortcut.as_str()),
            ("Alt+Q", "F8")
        );
    }

    #[test]
    fn removed_looks_and_highlight_fields_load_as_ring_and_comet_and_the_dial_is_kept() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("settings.json");
        fs::write(
            &p,
            r#"{"menu_style":"dial","guide_style":"halo","highlight_shortcut":"Ctrl+Alt+P","highlight_mouse":"back","chat_shortcut":"F8","keys_version":2}"#,
        )
        .unwrap();
        let s = load(&p);
        assert_eq!(s.chat_shortcut, "F8", "the rest of the file is read");
        assert_eq!(s.menu_style, "dial", "the dial is back");
        assert!(!super::Settings::default().menu_is_dial());
        let arc = super::Settings {
            menu_style: "arc".into(),
            ..super::Settings::default()
        };
        assert!(!arc.menu_is_dial(), "the removed arc opens as the ring");
        assert!(
            !p.with_extension("json.bak").exists(),
            "not taken as corrupt"
        );
        save(&p, &s).unwrap();
        let written = fs::read_to_string(&p).unwrap();
        assert!(
            written.contains("\"menu_style\": \"dial\"")
                || written.contains("\"menu_style\":\"dial\"")
        );
        for gone in ["guide_style", "highlight"] {
            assert!(!written.contains(gone), "{gone} is dropped on save");
        }
    }

    #[test]
    fn a_fresh_profile_holds_four_shortcuts() {
        use crate::shortcut::Slot;
        let s = Settings::default();
        let slots: Vec<Slot> = s.active_shortcuts().into_iter().map(|(k, _)| k).collect();
        assert_eq!(slots, [Slot::Main, Slot::Chat, Slot::Command, Slot::Find]);
        let mut s = s;
        s.command_enabled = false;
        assert!(
            !s.active_shortcuts()
                .iter()
                .any(|(k, _)| *k == Slot::Command),
            "voice command off releases Ctrl+Alt+G"
        );
        s.speak_shortcut_on = true;
        s.dictate_enabled = true;
        assert_eq!(s.active_shortcuts().len(), 5);
    }

    #[test]
    fn chat_moves_off_alt_q_once_and_older_files_keep_their_shortcuts() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("settings.json");
        fs::write(&p, r#"{"chat_shortcut":"Alt+Q","keys_version":1}"#).unwrap();
        let s = load(&p);
        assert_eq!(s.chat_shortcut, "Ctrl+Alt+Q");
        assert_eq!(s.keys_version, KEYS_VERSION);
        assert!(
            s.speak_shortcut_on && s.translate_shortcut_on && s.brook_shortcut_on,
            "an update never silently drops a working shortcut"
        );
        // chosen again after the move: kept
        save(
            &p,
            &Settings {
                chat_shortcut: "Alt+Q".into(),
                speak_shortcut_on: false,
                ..s
            },
        )
        .unwrap();
        let s = load(&p);
        assert_eq!(s.chat_shortcut, "Alt+Q");
        assert!(
            !s.speak_shortcut_on,
            "switched off after the update: stays off"
        );
        // a custom chat shortcut is kept
        fs::write(&p, r#"{"chat_shortcut":"Ctrl+Shift+K","keys_version":1}"#).unwrap();
        assert_eq!(load(&p).chat_shortcut, "Ctrl+Shift+K");
        // Ctrl+Alt+Q already taken by another slot: chat stays where it was
        fs::write(
            &p,
            r#"{"chat_shortcut":"Alt+Q","speak_shortcut":"Alt+Ctrl+Q","keys_version":1}"#,
        )
        .unwrap();
        assert_eq!(load(&p).chat_shortcut, "Alt+Q");
    }

    #[test]
    fn voice_and_sound_settings_round_trip_and_volume_is_bounded() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("settings.json");
        let s = Settings {
            voice_engine: VoiceEngine::Windows,
            provider_voice: "Kore".into(),
            sfx_enabled: false,
            sfx_volume: 25,
            ..Default::default()
        };
        save(&p, &s).unwrap();
        assert_eq!(load(&p), s);
        assert!(std::fs::read_to_string(&p).unwrap().contains("\"windows\""));
        fs::write(&p, r#"{"sfx_volume":4000}"#).unwrap();
        assert_eq!(load(&p).sfx_volume, 100);
    }

    #[test]
    fn pebble_life_defaults_to_playful_and_round_trips() {
        use crate::life::{Behavior, LifeConfig, Personality};
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("settings.json");
        fs::write(&p, r#"{"dock":"top_left"}"#).unwrap();
        assert_eq!(
            load(&p).pebble_life.personality,
            Personality::Playful,
            "an older file gets the default"
        );
        let s = Settings {
            pebble_life: LifeConfig {
                personality: Personality::Custom,
                custom: [Behavior::Hop, Behavior::Hum].into(),
                energy: 3,
            },
            ..Default::default()
        };
        save(&p, &s).unwrap();
        assert_eq!(load(&p), s);
        fs::write(&p, r#"{"pebble_life":{"personality":"sleepy"}}"#).unwrap();
        let l = load(&p).pebble_life;
        assert_eq!((l.personality, l.energy()), (Personality::Sleepy, 4));
    }

    #[test]
    fn pebble_mascot_defaults_to_kumo_and_round_trips() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("settings.json");
        fs::write(&p, r#"{"dock":"top_left"}"#).unwrap();
        assert_eq!(load(&p).pebble_mascot, "kumo", "an older file gets Kumo");
        let s = Settings {
            pebble_mascot: "mochi".into(),
            ..Default::default()
        };
        save(&p, &s).unwrap();
        assert_eq!(load(&p).pebble_mascot, "mochi");
    }

    #[test]
    fn kumo_drop_is_off_by_default_and_round_trips() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("settings.json");
        fs::write(&p, r#"{"dock":"top_left"}"#).unwrap();
        let old = load(&p);
        assert!(
            !old.pebble_drop,
            "an older file never starts catching files"
        );
        assert_eq!(old.pebble_drop_catch, "mist");
        assert_eq!(old.pebble_drop_actions, crate::drop::DEFAULT_RING);
        assert_eq!(old.pebble_drop_undo, 5);
        assert!(old.pebble_drop_own.is_empty() && old.pebble_drop_names.is_empty());
        assert_eq!(old.pebble_drop_tidy_to, "");
        let mine = crate::drop::Own {
            id: "own1".into(),
            name: "3-line summary".into(),
            kind: "ai".into(),
            prompt: "Summarize this file in 3 bullets.".into(),
            program: String::new(),
        };
        let s = Settings {
            pebble_drop: true,
            pebble_drop_catch: "inhale".into(),
            pebble_drop_actions: vec!["zip".into(), "own1".into(), "read".into(), "own2".into()],
            pebble_drop_undo: 10,
            pebble_drop_own: vec![mine.clone()],
            pebble_drop_names: [("zip".to_string(), "Pack".to_string())].into(),
            pebble_drop_tidy_to: r"D:\Sorted".into(),
            ..Default::default()
        };
        save(&p, &s).unwrap();
        let back = load(&p);
        assert!(back.pebble_drop);
        assert_eq!(back.pebble_drop_catch, "inhale");
        assert_eq!(
            back.pebble_drop_actions,
            ["chat", "zip", "own1", "read"],
            "load drops a ring entry with no action behind it and keeps Ask anything"
        );
        assert_eq!(back.pebble_drop_undo, 10);
        assert_eq!(back.pebble_drop_own, [mine]);
        assert_eq!(back.pebble_drop_names["zip"], "Pack");
        assert_eq!(back.pebble_drop_tidy_to, r"D:\Sorted");
    }

    #[test]
    fn save_leaves_no_temp_file() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("settings.json");
        save(&p, &Settings::default()).unwrap();
        assert!(!p.with_extension("json.tmp").exists());
    }
}
