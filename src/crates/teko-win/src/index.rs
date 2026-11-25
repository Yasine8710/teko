//! The file list Finder searches: names, sizes and dates of the files in the user folders, kept
//! in memory. A walk of about 27,000 files takes half a second, so it simply runs again in the
//! background when Finder opens and the list is stale; nothing is stored on disk.

use std::collections::HashSet;
use std::os::windows::fs::MetadataExt;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, RwLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use teko_core::find::Entry;

/// Folders that are never worth walking.
const SKIP_DIRS: &[&str] = &[
    "node_modules",
    ".git",
    "appdata",
    "$recycle.bin",
    ".cache",
    "__pycache__",
    ".venv",
];
const REPARSE_POINT: u32 = 0x400;
const MAX_ENTRIES: usize = 1_500_000;
const MAX_WALK: Duration = Duration::from_secs(30);
/// A list younger than this is used as it is.
const FRESH: Duration = Duration::from_secs(45);

static ENTRIES: RwLock<Vec<Entry>> = RwLock::new(Vec::new());
static BUILT: Mutex<Option<Instant>> = Mutex::new(None);
static SCANNING: AtomicBool = AtomicBool::new(false);

/// The six user folders, plus OneDrive when it exists.
pub fn roots() -> Vec<PathBuf> {
    let mut r = crate::search::user_folders();
    if let Some(od) = std::env::var_os("OneDrive")
        .map(PathBuf::from)
        .filter(|p| p.is_dir())
    {
        r.push(od);
    }
    r
}

/// Walks `roots`; stops at the time or entry cap. A path seen twice (OneDrive holds Documents)
/// is kept once.
pub fn walk(roots: &[PathBuf], deadline: Instant, cap: usize) -> Vec<Entry> {
    let mut out = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    let mut stack: Vec<PathBuf> = roots.to_vec();
    while let Some(dir) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&dir) else {
            continue;
        };
        for e in rd.flatten() {
            if out.len() >= cap || Instant::now() >= deadline {
                return out;
            }
            let Ok(meta) = e.metadata() else { continue };
            // Links and junctions can loop back: never followed.
            if meta.file_attributes() & REPARSE_POINT != 0 {
                continue;
            }
            let path = e.path();
            if meta.is_dir() {
                let name = e.file_name().to_string_lossy().to_lowercase();
                if !SKIP_DIRS.contains(&name.as_str()) {
                    stack.push(path);
                }
                continue;
            }
            let Some(p) = path.to_str() else { continue };
            if !seen.insert(p.to_lowercase()) {
                continue;
            }
            let modified = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map_or(0, |d| d.as_secs() as i64);
            out.push(Entry::new(p, meta.len(), modified));
        }
    }
    out
}

/// Starts a background rescan unless one is running or the list is fresh. `force` ignores freshness.
pub fn refresh(force: bool) {
    let fresh = BUILT
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .is_some_and(|t| t.elapsed() < FRESH);
    if (fresh && !force) || SCANNING.swap(true, Ordering::AcqRel) {
        return;
    }
    let started = std::thread::Builder::new()
        .name("find-index".into())
        .spawn(|| {
            let list = walk(&roots(), Instant::now() + MAX_WALK, MAX_ENTRIES);
            *ENTRIES.write().unwrap_or_else(|e| e.into_inner()) = list;
            *BUILT.lock().unwrap_or_else(|e| e.into_inner()) = Some(Instant::now());
            SCANNING.store(false, Ordering::Release);
        });
    if started.is_err() {
        SCANNING.store(false, Ordering::Release);
    }
}

/// Runs `f` over the current list.
pub fn with_entries<R>(f: impl FnOnce(&[Entry]) -> R) -> R {
    f(&ENTRIES.read().unwrap_or_else(|e| e.into_inner()))
}

/// (files known, scanning now, built at least once)
pub fn status() -> (usize, bool, bool) {
    (
        with_entries(<[Entry]>::len),
        SCANNING.load(Ordering::Acquire),
        BUILT.lock().unwrap_or_else(|e| e.into_inner()).is_some(),
    )
}

pub fn now_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn walk_lists_files_with_sizes_skips_junk_dirs_and_dedupes() {
        let d = tempfile::tempdir().unwrap();
        let r = d.path();
        fs::create_dir_all(r.join("a/b")).unwrap();
        fs::create_dir_all(r.join("node_modules/x")).unwrap();
        fs::create_dir_all(r.join("AppData")).unwrap();
        fs::write(r.join("a/one.txt"), "12345").unwrap();
        fs::write(r.join("a/b/Deux é.pdf"), "x").unwrap();
        fs::write(r.join("node_modules/x/skip.js"), "x").unwrap();
        fs::write(r.join("AppData/skip.dat"), "x").unwrap();
        let roots = [r.to_path_buf(), r.join("a")];
        let got = walk(&roots, Instant::now() + Duration::from_secs(5), 100);
        let mut names: Vec<_> = got.iter().map(|e| e.name.clone()).collect();
        names.sort();
        assert_eq!(names, vec!["Deux é.pdf", "one.txt"]);
        let one = got.iter().find(|e| e.name == "one.txt").unwrap();
        assert_eq!((one.size, one.ext.as_str()), (5, "txt"));
        assert!(one.modified > 1_600_000_000);
        assert!(got
            .iter()
            .find(|e| e.name.starts_with("Deux"))
            .unwrap()
            .lower
            .contains("deux e.pdf"));
    }

    #[test]
    fn the_entry_cap_and_deadline_stop_the_walk() {
        let d = tempfile::tempdir().unwrap();
        for i in 0..20 {
            fs::write(d.path().join(format!("f{i}.txt")), "x").unwrap();
        }
        let root = [d.path().to_path_buf()];
        assert_eq!(
            walk(&root, Instant::now() + Duration::from_secs(5), 7).len(),
            7
        );
        assert!(walk(&root, Instant::now(), 100).is_empty());
    }

    #[test]
    fn a_missing_root_is_not_an_error() {
        let gone = [PathBuf::from(r"C:\definitely\not\here")];
        assert!(walk(&gone, Instant::now() + Duration::from_secs(1), 10).is_empty());
    }
}
