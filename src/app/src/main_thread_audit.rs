//! Main-thread rule (#188): a sync `#[tauri::command]` runs on the main thread inside a WebView2
//! callback. If it waits there (a channel, `block_on`, a thread join, or Kumo's `rect_off_main`,
//! which asks the main thread itself), every window freezes until the wait ends, and forever when
//! the other side needs the main thread. Such a command must be `async` or hand the work to
//! `crate::lock::off_callback`. This test reads every app source file and fails on a sync command
//! that waits directly.

use std::path::Path;

/// Calls that park the calling thread.
const WAITS: [&str; 5] = [
    "block_on(",
    ".recv(",
    ".recv_timeout(",
    ".join()",
    "rect_off_main(",
];

/// (name, body) of every sync command in `src`.
fn sync_commands(src: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut rest = src;
    while let Some(i) = rest.find("#[tauri::command]") {
        rest = &rest[i + "#[tauri::command]".len()..];
        let Some(f) = rest.find("fn ") else { break };
        let head = &rest[..f];
        let Some(open) = rest[f..].find('{').map(|o| f + o) else {
            break;
        };
        if head.contains("async") {
            continue;
        }
        let name = rest[f + 3..]
            .split(|c: char| !(c.is_alphanumeric() || c == '_'))
            .next()
            .unwrap_or("")
            .to_string();
        let mut depth = 0;
        let mut end = rest.len();
        for (n, c) in rest[open..].char_indices() {
            match c {
                '{' => depth += 1,
                '}' => {
                    depth -= 1;
                    if depth == 0 {
                        end = open + n + 1;
                        break;
                    }
                }
                _ => {}
            }
        }
        out.push((name, rest[open..end].to_string()));
        rest = &rest[end..];
    }
    out
}

fn offenders(src: &str) -> Vec<String> {
    sync_commands(src)
        .into_iter()
        .filter_map(|(name, body)| {
            let hits: Vec<&str> = WAITS.into_iter().filter(|w| body.contains(w)).collect();
            (!hits.is_empty()).then(|| format!("{name} waits on {hits:?}"))
        })
        .collect()
}

#[test]
fn the_scanner_finds_what_it_should() {
    let src = r#"
        #[tauri::command]
        pub fn bad(app: AppHandle) -> Option<Rect> { if x { y() } crate::pebble::rect_off_main(&app) }
        #[tauri::command]
        pub async fn fine(app: AppHandle) { rx.recv_timeout(d); }
        #[tauri::command]
        pub fn also_fine(app: AppHandle) { crate::lock::off_callback(move || {}); }
        #[tauri::command]
        #[allow(clippy::too_many_arguments)]
        pub fn bad2() { tauri::async_runtime::block_on(f()); }
    "#;
    let names: Vec<String> = sync_commands(src).into_iter().map(|c| c.0).collect();
    assert_eq!(names, ["bad", "also_fine", "bad2"]);
    let bad = offenders(src);
    assert_eq!(bad.len(), 2, "{bad:?}");
    assert!(bad[0].starts_with("bad ") && bad[1].starts_with("bad2 "));
}

#[test]
fn no_sync_command_waits_on_the_main_thread() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let (mut all, mut scanned) = (Vec::new(), 0);
    for entry in std::fs::read_dir(dir).unwrap().flatten() {
        let path = entry.path();
        if path.extension().is_none_or(|e| e != "rs") || path.ends_with("main_thread_audit.rs") {
            continue;
        }
        let src = std::fs::read_to_string(&path).unwrap();
        let prod = src.split("#[cfg(test)]").next().unwrap_or("");
        scanned += sync_commands(prod).len();
        let file = path.file_name().unwrap().to_string_lossy().to_string();
        all.extend(offenders(prod).into_iter().map(|o| format!("{file}: {o}")));
    }
    assert!(scanned > 50, "only {scanned} sync commands found");
    assert!(
        all.is_empty(),
        "make these async or use lock::off_callback: {all:?}"
    );
}
