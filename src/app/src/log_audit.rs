//! Privacy rule: the log (`%APPDATA%\Teko\teko.log`) never holds what the user selected, asked,
//! said, saw or typed, and never a key. This test reads every source file of the app and fails
//! when a `log(&format!(...))` call names such a value.

use std::path::Path;

/// Names of values that carry user content. A log call may not use any of them.
const FORBIDDEN: [&str; 17] = [
    "text",
    "selection",
    "question",
    "transcript",
    "answer",
    "prompt",
    "api_key",
    "key",
    "wav",
    "content",
    "title",
    "png",
    "shot",
    "clip",
    "message",
    "reply",
    "body",
];

/// The argument text of every `log(&format!(` call: from the `format!` paren to its match.
fn log_calls(src: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = src;
    while let Some(i) = rest.find("log(&format!(") {
        let after = &rest[i + "log(&format!(".len()..];
        let (mut depth, mut in_str, mut esc) = (1, false, false);
        let mut end = after.len();
        for (n, c) in after.char_indices() {
            if in_str {
                match (esc, c) {
                    (true, _) => esc = false,
                    (false, '\\') => esc = true,
                    (false, '"') => in_str = false,
                    _ => {}
                }
                continue;
            }
            match c {
                '"' => in_str = true,
                '(' => depth += 1,
                ')' => {
                    depth -= 1;
                    if depth == 0 {
                        end = n;
                        break;
                    }
                }
                _ => {}
            }
        }
        out.push(after[..end].to_string());
        rest = &after[end.min(after.len())..];
    }
    out
}

/// Identifiers inside a call: format arguments and `{inline}` names.
fn words(call: &str) -> Vec<String> {
    let mut v = Vec::new();
    let mut cur = String::new();
    for c in call.chars().chain(std::iter::once(' ')) {
        if c.is_alphanumeric() || c == '_' {
            cur.push(c);
        } else if !cur.is_empty() {
            v.push(std::mem::take(&mut cur));
        }
    }
    v
}

fn offenders(src: &str) -> Vec<String> {
    log_calls(src)
        .into_iter()
        .filter(|c| words(c).iter().any(|w| FORBIDDEN.contains(&w.as_str())))
        .collect()
}

#[test]
fn the_scanner_finds_what_it_should() {
    let src = r#"
        log(&format!("capture failed: {e:?}"));
        log(&format!("saved {} words", text.len()));
        log(&format!("a (nested) call {}", f(x)));
        log(&format!("clip {sel}"));
    "#;
    let calls = log_calls(src);
    assert_eq!(calls.len(), 4);
    let bad = offenders(src);
    assert_eq!(bad.len(), 2, "{bad:?}");
    assert!(bad[0].contains("text.len()") && bad[1].contains("clip"));
    assert!(offenders("log(&format!(\"plain {e}\"))").is_empty());
}

#[test]
fn no_log_call_names_user_content() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut all = Vec::new();
    let mut scanned = 0;
    for entry in std::fs::read_dir(dir).unwrap().flatten() {
        let path = entry.path();
        if path.extension().is_none_or(|e| e != "rs") || path.ends_with("log_audit.rs") {
            continue;
        }
        let src = std::fs::read_to_string(&path).unwrap();
        // Test modules may log whatever they like; they never run in the app.
        let prod = src.split("#[cfg(test)]").next().unwrap_or("");
        scanned += log_calls(prod).len();
        for bad in offenders(prod) {
            all.push(format!(
                "{}: log(&format!({bad}))",
                path.file_name().unwrap().to_string_lossy()
            ));
        }
    }
    assert!(
        scanned >= 25,
        "the audit read only {scanned} log calls: is it looking in the right place?"
    );
    assert!(
        all.is_empty(),
        "these log calls may write user content:\n{}",
        all.join("\n")
    );
}
