//! Find files: Windows Search through Windows.Storage.Search, else a capped name walk.
//!
//! Why this API: a StorageFolder query with `IndexerOption::OnlyUseIndexer` is answered by the
//! SystemIndex in four WinRT calls. OLE DB from Rust needs ICommandText, accessors and row
//! binding by hand, and enumerating a `search-ms:` shell folder failed here with E_UNEXPECTED
//! on IEnumShellItems::Next. No PowerShell, no process.
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};
use std::thread;
use std::time::{Duration, Instant, SystemTime};
use windows::core::{GUID, HSTRING};
use windows::Storage::Search::{FolderDepth, IndexerOption, QueryOptions};
use windows::Storage::StorageFolder;
use windows::Win32::System::Com::{
    CoInitializeEx, CoTaskMemFree, CoUninitialize, COINIT_MULTITHREADED,
};
use windows::Win32::UI::Shell::{
    FOLDERID_Desktop, FOLDERID_Documents, FOLDERID_Downloads, FOLDERID_Music, FOLDERID_Pictures,
    FOLDERID_Videos, SHGetKnownFolderPath, KF_FLAG_DEFAULT,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    File,
    Folder,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileHit {
    pub path: PathBuf,
    pub name: String,
    pub kind: Kind,
    pub modified: Option<SystemTime>,
}

/// Time and entry caps of the fallback walk, so a huge Documents folder cannot hang Find.
const WALK_TIME: Duration = Duration::from_secs(3);
const WALK_ENTRIES: usize = 200_000;

/// Up to `limit` hits for `query`, newest first, from Desktop, Documents, Downloads, Pictures,
/// Videos and Music. Asks the index for at most `timeout`; when it does not answer, or finds
/// nothing (the folders may not be indexed), falls back to a capped name walk.
pub fn find_files(query: &str, limit: usize, timeout: Duration) -> Vec<FileHit> {
    match find_indexed(query, limit, timeout) {
        Some(hits) if !hits.is_empty() => hits,
        _ => walk(
            &user_folders(),
            query,
            limit,
            Instant::now() + WALK_TIME,
            WALK_ENTRIES,
        ),
    }
}

pub fn user_folders() -> Vec<PathBuf> {
    [
        FOLDERID_Desktop,
        FOLDERID_Documents,
        FOLDERID_Downloads,
        FOLDERID_Pictures,
        FOLDERID_Videos,
        FOLDERID_Music,
    ]
    .iter()
    .filter_map(known_folder)
    .collect()
}

/// Where Kumo drop tidies things to (the known folders, wherever Windows or OneDrive moved them).
pub fn homes() -> teko_core::drop::Homes {
    let home = std::env::var_os("USERPROFILE")
        .map(PathBuf::from)
        .unwrap_or_default();
    let get = |id: &GUID, name: &str| known_folder(id).unwrap_or_else(|| home.join(name));
    teko_core::drop::Homes {
        documents: get(&FOLDERID_Documents, "Documents"),
        pictures: get(&FOLDERID_Pictures, "Pictures"),
        videos: get(&FOLDERID_Videos, "Videos"),
        music: get(&FOLDERID_Music, "Music"),
        downloads: get(&FOLDERID_Downloads, "Downloads"),
    }
}

/// Windows Search only, over the same user folders. None when the index did not answer in
/// time or failed.
pub fn find_indexed(query: &str, limit: usize, timeout: Duration) -> Option<Vec<FileHit>> {
    if query.trim().is_empty() || limit == 0 {
        return Some(Vec::new());
    }
    let roots = user_folders();
    let query = query.trim().to_owned();
    let stop = Arc::new(AtomicBool::new(false));
    let (tx, rx) = mpsc::channel();
    let worker_stop = stop.clone();
    // On timeout the worker sees `stop` between folders and items and exits on its own.
    thread::spawn(move || {
        let _ = tx.send(with_mta(|| {
            let mut hits = Vec::new();
            for root in &roots {
                if hits.len() >= limit || worker_stop.load(Ordering::Relaxed) {
                    break;
                }
                hits.extend(indexed(root, &query, limit - hits.len(), &worker_stop)?);
            }
            Ok::<_, windows::core::Error>(hits)
        }));
    });
    let out = rx.recv_timeout(timeout).ok().and_then(Result::ok);
    stop.store(true, Ordering::Relaxed);
    out.map(sorted)
}

fn with_mta<T>(f: impl FnOnce() -> T) -> T {
    let inited = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok();
    let out = f();
    if inited {
        unsafe { CoUninitialize() };
    }
    out
}

fn indexed(
    root: &Path,
    query: &str,
    limit: usize,
    stop: &AtomicBool,
) -> windows::core::Result<Vec<FileHit>> {
    let folder = StorageFolder::GetFolderFromPathAsync(&HSTRING::from(root.as_os_str()))?.get()?;
    let opts = QueryOptions::new()?;
    opts.SetFolderDepth(FolderDepth::Deep)?;
    opts.SetIndexerOption(IndexerOption::OnlyUseIndexer)?;
    // AQS: plain words match names and contents, like the Explorer search box.
    opts.SetUserSearchFilter(&HSTRING::from(query))?;
    let items = folder
        .CreateItemQueryWithOptions(&opts)?
        .GetItemsAsync(0, limit as u32)?
        .get()?;
    let mut hits = Vec::new();
    for item in items {
        if stop.load(Ordering::Relaxed) {
            break;
        }
        if let Some(h) = hit(Path::new(&item.Path()?.to_os_string())) {
            hits.push(h);
        }
    }
    Ok(hits)
}

/// The Pictures folder (it may live in OneDrive).
pub fn pictures_folder() -> Option<PathBuf> {
    known_folder(&FOLDERID_Pictures)
}

/// The Downloads folder.
pub fn downloads_folder() -> Option<PathBuf> {
    known_folder(&FOLDERID_Downloads)
}

/// The Documents folder, where Windows really keeps it (OneDrive backup moves it).
pub fn documents_folder() -> Option<PathBuf> {
    known_folder(&FOLDERID_Documents)
}

pub(crate) fn known_folder(id: &GUID) -> Option<PathBuf> {
    unsafe {
        let p = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).ok()?;
        let s = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as _));
        s.map(PathBuf::from)
    }
}

fn hit(path: &Path) -> Option<FileHit> {
    let meta = std::fs::metadata(path).ok()?;
    Some(FileHit {
        name: path.file_name()?.to_string_lossy().into_owned(),
        path: path.to_path_buf(),
        kind: if meta.is_dir() {
            Kind::Folder
        } else {
            Kind::File
        },
        modified: meta.modified().ok(),
    })
}

fn sorted(mut hits: Vec<FileHit>) -> Vec<FileHit> {
    hits.sort_by_key(|h| std::cmp::Reverse(h.modified));
    hits
}

/// Breadth-first name walk: every whitespace-separated term must appear in the name, ignoring
/// case. Links and junctions are not followed. Stops at `deadline`, `max_entries` or `limit`.
/// shortcut: case-insensitive only, not accent-insensitive ("resume" misses "résumé"); fold
/// diacritics if users ask.
pub fn walk(
    roots: &[PathBuf],
    query: &str,
    limit: usize,
    deadline: Instant,
    max_entries: usize,
) -> Vec<FileHit> {
    let terms: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
    let mut hits = Vec::new();
    if terms.is_empty() {
        return hits;
    }
    let mut queue: std::collections::VecDeque<PathBuf> = roots.iter().cloned().collect();
    let mut seen = 0usize;
    'outer: while let Some(dir) = queue.pop_front() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for e in entries.flatten() {
            seen += 1;
            if hits.len() >= limit || seen > max_entries || Instant::now() >= deadline {
                break 'outer;
            }
            let Ok(ft) = e.file_type() else { continue };
            if ft.is_symlink() {
                continue;
            }
            let name = e.file_name().to_string_lossy().to_lowercase();
            if terms.iter().all(|t| name.contains(t.as_str())) {
                if let Some(h) = hit(&e.path()) {
                    hits.push(h);
                }
            }
            if ft.is_dir() {
                queue.push_back(e.path());
            }
        }
    }
    sorted(hits)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_query_finds_nothing_without_asking_the_index() {
        assert_eq!(find_indexed("  ", 5, Duration::ZERO), Some(Vec::new()));
        assert!(walk(&[std::env::temp_dir()], " ", 5, Instant::now(), 10).is_empty());
    }
}
