//! Crash reports. Text only: a memory dump could hold API keys or clipboard text, so Teko writes
//! the panic message, its place in the code and the call stack, with the user's home folder
//! hidden. Nothing leaves the PC without a click.

use std::io;
use std::path::{Path, PathBuf};

/// Newest reports kept on disk.
pub const KEEP: usize = 5;
/// Longest report body put into a pre-filled issue link (characters, before encoding).
pub const MAX_ISSUE_BODY: usize = 3500;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Report {
    pub version: String,
    pub os: String,
    pub message: String,
    pub location: String,
    pub backtrace: String,
    /// Unix seconds.
    pub when: u64,
}

/// Replaces every spelling of the user's home folder with `%USERPROFILE%`.
pub fn redact(text: &str, home: Option<&str>) -> String {
    let Some(home) = home.map(str::trim).filter(|h| h.len() > 3) else {
        return text.to_string();
    };
    // ASCII lowercasing keeps every byte offset, so matches map straight back onto `text`.
    let hay = text.to_ascii_lowercase();
    let needle = home.to_ascii_lowercase();
    let mut out = String::with_capacity(text.len());
    let mut pos = 0;
    while let Some(i) = hay[pos..].find(&needle) {
        out.push_str(&text[pos..pos + i]);
        out.push_str("%USERPROFILE%");
        pos += i + needle.len();
    }
    out.push_str(&text[pos..]);
    // The same folder written with forward slashes.
    let fwd = home.replace('\\', "/");
    if fwd != home {
        return redact(&out, Some(&fwd));
    }
    out
}

pub fn format_report(r: &Report, home: Option<&str>) -> String {
    let text = format!(
        "Teko crash report\nVersion: {}\nSystem: {}\nTime (unix): {}\n\nMessage: {}\nLocation: {}\n\nCall stack:\n{}\n",
        r.version,
        r.os,
        r.when,
        r.message.trim(),
        r.location,
        r.backtrace.trim_end()
    );
    redact(&text, home)
}

pub fn file_name(when: u64) -> String {
    format!("crash-{when}.txt")
}

fn is_report(name: &str) -> bool {
    name.strip_prefix("crash-")
        .and_then(|n| n.strip_suffix(".txt"))
        .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}

/// Writes the report, then deletes all but the newest `KEEP`.
pub fn save(dir: &Path, when: u64, text: &str) -> io::Result<PathBuf> {
    std::fs::create_dir_all(dir)?;
    let path = dir.join(file_name(when));
    std::fs::write(&path, text)?;
    let all = list(dir);
    for (old, _) in all.iter().skip(KEEP) {
        let _ = std::fs::remove_file(old);
    }
    Ok(path)
}

/// Report files with their unix time, newest first.
pub fn list(dir: &Path) -> Vec<(PathBuf, u64)> {
    let mut v: Vec<(PathBuf, u64)> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().into_string().ok()?;
            is_report(&name).then_some(())?;
            let when = name[6..name.len() - 4].parse().ok()?;
            Some((e.path(), when))
        })
        .collect();
    v.sort_by_key(|(_, w)| std::cmp::Reverse(*w));
    v
}

/// The newest report's text, if any.
pub fn newest(dir: &Path) -> Option<String> {
    let (path, _) = list(dir).into_iter().next()?;
    std::fs::read_to_string(path).ok()
}

pub fn clear(dir: &Path) {
    for (p, _) in list(dir) {
        let _ = std::fs::remove_file(p);
    }
}

/// Percent-encodes everything except unreserved characters (RFC 3986).
pub fn percent_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len() * 2);
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// How many lines of teko.log go with feedback.
pub const FEEDBACK_LOG_LINES: usize = 50;

/// The body of a "Send feedback" issue (#80): a space for the person's words, then the version,
/// Windows and the last lines of teko.log (which never names user content: see `log_audit`),
/// with the home folder hidden. The person edits all of it on GitHub before sending.
pub fn feedback_report(version: &str, windows: &str, log: &str, home: Option<&str>) -> String {
    let lines: Vec<&str> = log.lines().collect();
    let tail = lines[lines.len().saturating_sub(FEEDBACK_LOG_LINES)..].join("\n");
    let text = format!(
        "What happened, or what would you like?\n\n\n\n---\nTeko {version}\n{windows}\n\nLast {} lines of teko.log:\n```\n{tail}\n```\n",
        FEEDBACK_LOG_LINES
    );
    redact(&text, home)
}

/// A GitHub "new issue" link with the title and report filled in. A long report is cut; the
/// person sees the whole text in the window and can paste it.
pub fn issue_url(repo: &str, title: &str, report: &str) -> String {
    let body: String = if report.chars().count() > MAX_ISSUE_BODY {
        let mut b: String = report.chars().take(MAX_ISSUE_BODY).collect();
        b.push_str("\n… (cut; the full report was longer)");
        b
    } else {
        report.to_string()
    };
    format!(
        "https://github.com/{repo}/issues/new?title={}&body={}",
        percent_encode(title),
        percent_encode(&body)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn report() -> Report {
        Report {
            version: "0.1.0".into(),
            os: "windows x86_64".into(),
            message: "index out of bounds".into(),
            location: "C:\\Users\\Ana\\projects\\teko\\src\\app\\src\\chat.rs:10:5".into(),
            backtrace: "   0: teko::chat\n   1: std::rt".into(),
            when: 1_700_000_000,
        }
    }

    #[test]
    fn feedback_carries_version_windows_and_only_the_last_log_lines() {
        let log: String = (1..=80)
            .map(|i| format!("line {i} at C:\\Users\\Ana\\x\n"))
            .collect();
        let r = feedback_report("0.21.0", "Windows 10.0.26200", &log, Some("C:\\Users\\Ana"));
        assert!(r.contains("Teko 0.21.0\nWindows 10.0.26200"));
        assert!(r.contains("line 31 ") && r.contains("line 80 ") && !r.contains("line 30 "));
        assert!(!r.contains("Ana") && r.contains("%USERPROFILE%"));
        assert!(feedback_report("1", "w", "", None).contains("```\n\n```"));
    }

    #[test]
    fn home_folder_is_hidden_in_every_spelling() {
        let home = Some("C:\\Users\\Ana");
        assert_eq!(
            redact("at C:\\Users\\Ana\\x.rs", home),
            "at %USERPROFILE%\\x.rs"
        );
        assert_eq!(
            redact("at c:\\users\\ana\\x.rs", home),
            "at %USERPROFILE%\\x.rs"
        );
        assert_eq!(
            redact("at C:/Users/Ana/x.rs", home),
            "at %USERPROFILE%/x.rs"
        );
        assert_eq!(
            redact("C:\\Users\\Ana and C:\\Users\\Ana", home),
            "%USERPROFILE% and %USERPROFILE%"
        );
        assert_eq!(redact("untouched", home), "untouched");
        assert_eq!(
            redact("C:\\Users\\Ana", None),
            "C:\\Users\\Ana",
            "no home known"
        );
        assert_eq!(redact("abc", Some("C")), "abc", "a tiny home is not a path");
    }

    #[test]
    fn report_has_the_facts_and_no_home_folder() {
        let t = format_report(&report(), Some("C:\\Users\\Ana"));
        assert!(t.contains("Version: 0.1.0") && t.contains("Message: index out of bounds"));
        assert!(t.contains("%USERPROFILE%\\projects\\teko") && !t.contains("Ana"));
        assert!(t.contains("0: teko::chat"));
    }

    #[test]
    fn save_lists_newest_first_and_keeps_five() {
        let d = tempfile::tempdir().unwrap();
        for w in 1..=8u64 {
            save(d.path(), w, &format!("r{w}")).unwrap();
        }
        let whens: Vec<u64> = list(d.path()).into_iter().map(|(_, w)| w).collect();
        assert_eq!(whens, [8, 7, 6, 5, 4]);
        assert_eq!(newest(d.path()).as_deref(), Some("r8"));
        std::fs::write(d.path().join("notes.txt"), "x").unwrap();
        std::fs::write(d.path().join("crash-abc.txt"), "x").unwrap();
        assert_eq!(list(d.path()).len(), 5, "other files are not reports");
        clear(d.path());
        assert!(list(d.path()).is_empty() && newest(d.path()).is_none());
        assert!(
            d.path().join("notes.txt").exists(),
            "clear touches only reports"
        );
    }

    #[test]
    fn missing_folder_has_no_reports() {
        let d = tempfile::tempdir().unwrap();
        assert!(list(&d.path().join("nope")).is_empty());
        assert!(newest(&d.path().join("nope")).is_none());
    }

    #[test]
    fn percent_encoding_is_rfc_3986() {
        assert_eq!(percent_encode("a b&c=d/é"), "a%20b%26c%3Dd%2F%C3%A9");
        assert_eq!(percent_encode("AZaz09-._~"), "AZaz09-._~");
        assert_eq!(percent_encode("\n"), "%0A");
    }

    #[test]
    fn issue_link_is_encoded_and_a_long_report_is_cut() {
        let u = issue_url("o/r", "Crash: x & y", "line1\nline2");
        assert_eq!(
            u,
            "https://github.com/o/r/issues/new?title=Crash%3A%20x%20%26%20y&body=line1%0Aline2"
        );
        let long = "é".repeat(MAX_ISSUE_BODY + 50);
        let u = issue_url("o/r", "t", &long);
        let body = u.split("&body=").nth(1).unwrap();
        assert!(body.len() < MAX_ISSUE_BODY * 6 + 200);
        assert!(body.ends_with("longer%29"), "{body}");
        assert!(!u.contains('é') && !u.contains(' ') && !u.contains('\n'));
    }
}
