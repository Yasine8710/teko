//! Engine messages in the person's language (#170): errors, results and notifications written in
//! Rust read the same `ui/i18n/*.json` files the windows use. The app sets the language from the
//! settings when it starts and on every save; English fills any gap, then the key itself.

use std::collections::HashMap;
use std::sync::{OnceLock, RwLock};

const FILES: [(&str, &str); 8] = [
    ("en", include_str!("../../../ui/i18n/en.json")),
    ("fr", include_str!("../../../ui/i18n/fr.json")),
    ("ar", include_str!("../../../ui/i18n/ar.json")),
    ("es", include_str!("../../../ui/i18n/es.json")),
    ("de", include_str!("../../../ui/i18n/de.json")),
    ("fa", include_str!("../../../ui/i18n/fa.json")),
    ("tr", include_str!("../../../ui/i18n/tr.json")),
    ("zh", include_str!("../../../ui/i18n/zh.json")),
];

static LANG: RwLock<&str> = RwLock::new("en");

fn tables() -> &'static HashMap<&'static str, HashMap<String, String>> {
    static T: OnceLock<HashMap<&'static str, HashMap<String, String>>> = OnceLock::new();
    T.get_or_init(|| {
        FILES
            .iter()
            .map(|(l, json)| (*l, serde_json::from_str(json).unwrap_or_default()))
            .collect()
    })
}

/// One of en, fr, ar, es, de, fa, tr, zh for `code` (a region suffix like `fr-FR` is fine), else en.
pub fn base(code: &str) -> &'static str {
    let b = code
        .split(['-', '_'])
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
    FILES
        .iter()
        .map(|(l, _)| *l)
        .find(|l| *l == b)
        .unwrap_or("en")
}

/// Sets the language engine messages use: the settings' `ui_lang`.
pub fn set_lang(code: &str) {
    *LANG.write().unwrap_or_else(|e| e.into_inner()) = base(code);
}

pub fn lang() -> &'static str {
    *LANG.read().unwrap_or_else(|e| e.into_inner())
}

/// `key` in `lang` with `{name}` placeholders filled from `vars`.
pub fn tr_in(lang: &str, key: &str, vars: &[(&str, &str)]) -> String {
    let t = tables();
    let s = t[base(lang)]
        .get(key)
        .or_else(|| t["en"].get(key))
        .map_or(key, String::as_str);
    vars.iter()
        .fold(s.to_string(), |s, (k, v)| s.replace(&format!("{{{k}}}"), v))
}

/// `key` in the person's language.
pub fn t(key: &str) -> String {
    tr_in(lang(), key, &[])
}

/// `key` in the person's language with `{name}` placeholders filled.
pub fn tf(key: &str, vars: &[(&str, &str)]) -> String {
    tr_in(lang(), key, vars)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lookups_follow_the_language_and_fall_back() {
        assert_eq!(tr_in("en", "meeting.stop", &[]), "Stop");
        assert_ne!(tr_in("fr-FR", "meeting.stop", &[]), "Stop");
        assert_eq!(tr_in("xx", "meeting.stop", &[]), "Stop");
        assert_eq!(tr_in("de", "no.such.key", &[]), "no.such.key");
        assert_eq!(base("AR_eg"), "ar");
        assert!(tr_in("fr", "eng.made_folder", &[("name", "Projets")]).contains("Projets"));
        // The issue's check (#170): a muted mic and a taken shortcut, in French.
        assert!(tr_in("fr", "eng.mic.muted", &[]).starts_with("Votre micro est coupé"));
        assert!(
            tr_in("fr", "eng.shortcut.clash_one", &[("keys", "Ctrl+Alt+R")])
                .contains("Ctrl+Alt+R. Changez-le")
        );
    }

    /// Every key the Rust code asks for exists in English (test_i18n.py keeps the other four in step).
    #[test]
    fn every_engine_key_exists() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let en = &tables()["en"];
        let mut missing = Vec::new();
        let mut seen = 0;
        for dir in ["app/src", "crates/teko-core/src", "crates/teko-win/src"] {
            for e in std::fs::read_dir(root.join(dir)).unwrap().flatten() {
                if e.path().ends_with("i18n.rs") {
                    continue;
                }
                let src = std::fs::read_to_string(e.path()).unwrap_or_default();
                for part in src.split("\"eng.").skip(1) {
                    let key = format!("eng.{}", part.split('"').next().unwrap_or(""));
                    seen += 1;
                    if !en.contains_key(&key) {
                        missing.push(key);
                    }
                }
            }
        }
        assert!(seen > 50, "only {seen} engine keys found");
        assert!(missing.is_empty(), "keys missing from en.json: {missing:?}");
    }
}
