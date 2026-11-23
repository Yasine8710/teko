//! Find: the name walk against a temp tree this test creates, and (ignored) one real index query.
#![cfg(windows)]

use std::fs;
use std::path::PathBuf;
use std::time::{Duration, Instant};
use teko_win::search::{self, Kind};

struct TempTree(PathBuf);
impl Drop for TempTree {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn tree(tag: &str) -> TempTree {
    let root = std::env::temp_dir().join(format!("teko-search-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(root.join("deep/er")).unwrap();
    for f in [
        "zqxRapport final.txt",
        "deep/zqxrapport-draft.docx",
        "deep/er/Résumé zqx.pdf",
        "deep/er/تقرير zqx.txt",
        "unrelated.txt",
    ] {
        fs::write(root.join(f), b"x").unwrap();
    }
    fs::create_dir(root.join("zqxRapport folder")).unwrap();
    TempTree(root)
}

fn names(hits: &[search::FileHit]) -> Vec<String> {
    let mut v: Vec<String> = hits.iter().map(|h| h.name.clone()).collect();
    v.sort();
    v
}

fn later() -> Instant {
    Instant::now() + Duration::from_secs(10)
}

#[test]
fn walk_matches_all_terms_case_insensitively_in_any_language() {
    let t = tree("terms");
    let roots = [t.0.clone()];
    assert_eq!(
        names(&search::walk(&roots, "ZQX rapport", 10, later(), 1000)),
        [
            "zqxRapport final.txt",
            "zqxRapport folder",
            "zqxrapport-draft.docx"
        ]
    );
    assert_eq!(
        names(&search::walk(&roots, "résumé", 10, later(), 1000)),
        ["Résumé zqx.pdf"]
    );
    assert_eq!(
        names(&search::walk(&roots, "تقرير", 10, later(), 1000)),
        ["تقرير zqx.txt"]
    );
    let folder = search::walk(&roots, "folder", 10, later(), 1000);
    assert_eq!(folder[0].kind, Kind::Folder);
    assert!(folder[0].modified.is_some() && folder[0].path.is_dir());
}

#[test]
fn walk_respects_limit_entry_cap_and_deadline() {
    let t = tree("caps");
    let roots = [t.0.clone()];
    assert_eq!(search::walk(&roots, "zqx", 2, later(), 1000).len(), 2);
    // Root holds 3 entries plus "deep"; a cap of 4 never reaches the nested files.
    let capped = search::walk(&roots, "zqx", 10, later(), 4);
    assert!(capped
        .iter()
        .all(|h| h.path.parent() == Some(t.0.as_path())));
    assert!(search::walk(&roots, "zqx", 10, Instant::now(), 1000).is_empty());
}

/// Needs the Windows Search service and an indexed Documents folder, and the indexer may take
/// up to a minute to pick a new file up. Run with `cargo test -p teko-win --test search -- --ignored`.
#[test]
#[ignore = "needs an indexed Documents folder; not indexed on the dev PC (2026-11-24)"]
fn index_finds_a_new_file_in_documents() {
    let docs = PathBuf::from(std::env::var("USERPROFILE").unwrap()).join("Documents");
    let name = format!("tekoidx{}q.txt", std::process::id());
    let path = docs.join(&name);
    fs::write(&path, b"teko index probe").unwrap();
    let _cleanup = TempFile(path.clone());
    let end = Instant::now() + Duration::from_secs(240);
    loop {
        let hits = search::find_indexed(&name[..name.len() - 4], 5, Duration::from_secs(5))
            .expect("index did not answer");
        if hits.iter().any(|h| h.path == path) {
            break;
        }
        assert!(Instant::now() < end, "not indexed after 240 s: {hits:?}");
        std::thread::sleep(Duration::from_secs(3));
    }
}

struct TempFile(PathBuf);
impl Drop for TempFile {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}
