//! Language rule (#170): what Teko says in Rust (errors, notices, results, notifications) comes
//! from `i18n/*.json` through `teko_core::i18n`, so it follows the chosen language. This test
//! reads the app's and teko-win's source and fails on an English sentence literal that is not
//! on the short list below (window titles, file names, AI context and log context).

use std::path::Path;

/// Sentences that stay English on purpose, by their start.
const ALLOWED: [&str; 12] = [
    "Teko backup ",                       // the backup's file name
    "Folder \\\"{name}\\\"",              // a folder's listing, given to the AI
    "Meeting transcript:",                // the transcript, given to the AI
    "Dropped items Kumo could not read:", // dropped files listed for the AI
    "You are ",                           // AI prompts
    "You transcribe ",
    "Teko shortcuts", // window titles
    "Teko closed unexpectedly",
    "Teko is taking notes",
    "Welcome to Teko",
    "Teko settings",
    "the startup entry", // teko-win autostart: log context, never shown
];

/// English sentences in string literals of `src` (code before `#[cfg(test)]`, no comments or
/// log calls): a capital word, a space and a lowercase word.
fn sentences(src: &str) -> Vec<String> {
    let prod = src.split("#[cfg(test)]").next().unwrap_or("");
    let mut out = Vec::new();
    for line in prod.lines() {
        let s = line.trim();
        if s.starts_with("//") || s.starts_with("#[") || s.contains("log(&") {
            continue;
        }
        for lit in line.split('"').skip(1).step_by(2) {
            let mut words = lit.split(' ');
            let first = words.next().unwrap_or("");
            let capital = first.chars().next().is_some_and(|c| c.is_ascii_uppercase())
                && first
                    .chars()
                    .skip(1)
                    .all(|c| c.is_ascii_lowercase() || c == '\'');
            let lower = words.any(|w| w.len() > 1 && w.chars().all(|c| c.is_ascii_lowercase()));
            if capital && lower && lit.len() > 12 {
                out.push(lit.to_string());
            }
        }
    }
    out
}

fn allowed(s: &str) -> bool {
    ALLOWED.iter().any(|a| s.starts_with(a) || s.ends_with(a))
}

#[test]
fn the_scanner_finds_what_it_should() {
    let src = r#"
        return Err("Windows could not save the key.".into());
        notify(app, &teko_core::i18n::t("eng.update.current"));
        log(&format!("Shortcut registered: {slot:?}"));
        // "This is a comment about it"
        let a = "I couldn't find that program.";
        let b = "Ctrl+Alt+Q";
        #[cfg(test)]
        let c = "Tests may say anything here.";
    "#;
    assert_eq!(
        sentences(src),
        [
            "Windows could not save the key.",
            "I couldn't find that program."
        ]
    );
}

#[test]
fn no_english_sentence_skips_the_language_files() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut found = Vec::new();
    let mut files = 0;
    for dir in [root.join("src"), root.join("../crates/teko-win/src")] {
        for entry in std::fs::read_dir(dir).unwrap().flatten() {
            let path = entry.path();
            let name = path.file_name().unwrap().to_string_lossy().to_string();
            if path.extension().is_none_or(|e| e != "rs") || name.ends_with("_audit.rs") {
                continue;
            }
            files += 1;
            let src = std::fs::read_to_string(&path).unwrap();
            found.extend(
                sentences(&src)
                    .into_iter()
                    .filter(|s| !allowed(s))
                    .map(|s| format!("{name}: {s}")),
            );
        }
    }
    assert!(files > 40, "only {files} files read");
    assert!(
        found.is_empty(),
        "put these in i18n/*.json as eng.* keys and use teko_core::i18n::t/tf: {found:#?}"
    );
}
