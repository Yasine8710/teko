//! Kumo drop: what Kumo offers for a file or folder dragged onto it, and the plain file work
//! behind each action. No Windows API here: the app does OCR, speech and the clipboard.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

/// The ring holds at most this many actions; Ask Kumo (drop on Kumo itself) is always there.
pub const MAX_RING: usize = 6;
/// Every action this version can do, in ring order.
pub const ACTIONS: [&str; 7] = ["chat", "shred", "tidy", "zip", "copypath", "text", "read"];
pub const DEFAULT_RING: [&str; 5] = ["chat", "shred", "tidy", "zip", "text"];
/// Ask anything: the small chat with the dropped files and no preset task. Always in the ring.
pub const ALWAYS: &str = "chat";
/// Text read from a file for Extract text and Read aloud stops here.
const TEXT_CAP: usize = 64 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Pdf,
    Doc,
    Img,
    Video,
    Audio,
    Zip,
    Exe,
    Txt,
    Folder,
    Other,
}

pub fn kind_of(path: &Path, is_dir: bool) -> Kind {
    if is_dir {
        return Kind::Folder;
    }
    let ext = ext_of(path);
    let has = |list: &str| list.split(' ').any(|e| e == ext);
    if ext == "pdf" {
        Kind::Pdf
    } else if crate::office::is_office(&ext) || has("doc rtf odt") {
        Kind::Doc
    } else if has("png jpg jpeg gif bmp webp tif tiff heic") {
        Kind::Img
    } else if has("mp4 mov mkv avi webm wmv m4v") {
        Kind::Video
    } else if has("mp3 wav flac m4a ogg aac wma") {
        Kind::Audio
    } else if has("zip rar 7z tar gz") {
        Kind::Zip
    } else if has("exe msi msix appx") {
        Kind::Exe
    } else if has("txt md csv log json xml html htm css js ts rs py ini yaml yml toml srt") {
        Kind::Txt
    } else {
        Kind::Other
    }
}

fn ext_of(path: &Path) -> String {
    path.extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default()
}

/// Can `action` do anything with a `kind`? (Copy path and Shred work on everything.)
pub fn supports(action: &str, kind: Kind) -> bool {
    match action {
        "chat" | "shred" | "copypath" | "tidy" => true,
        "zip" => kind != Kind::Zip,
        "text" | "read" => matches!(kind, Kind::Img | Kind::Txt | Kind::Doc),
        _ => false,
    }
}

/// The person's own folders, found by the app (Windows known folders).
#[derive(Clone, Debug, Default)]
pub struct Homes {
    pub documents: PathBuf,
    pub pictures: PathBuf,
    pub videos: PathBuf,
    pub music: PathBuf,
    pub downloads: PathBuf,
}

/// Where Tidy up puts a `kind`.
pub fn home_for(kind: Kind, h: &Homes) -> PathBuf {
    match kind {
        Kind::Img => h.pictures.clone(),
        Kind::Video => h.videos.clone(),
        Kind::Audio => h.music.clone(),
        Kind::Exe => h.downloads.join("Installers"),
        Kind::Zip => h.downloads.join("Archives"),
        _ => h.documents.clone(),
    }
}

/// One suggestion: the action, a reason code (`drop.why.<code>` in i18n) and, for Tidy, where to.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Pick {
    pub action: &'static str,
    pub why: &'static str,
    pub dest: Option<String>,
}

/// What Kumo knows about a dropped item when it suggests.
pub struct Seen<'a> {
    pub path: &'a Path,
    pub kind: Kind,
    /// The same bytes already sit beside it under this name (a "(1)" or "- Copy" file).
    pub copy_of: Option<String>,
}

/// Up to three suggestions, best first, for Ask Kumo. Rules only, no AI.
pub fn picks(s: &Seen, h: &Homes) -> Vec<Pick> {
    let home = home_for(s.kind, h);
    let already_home = s.path.parent().is_some_and(|p| same_path(p, &home));
    let tidy = |why| Pick {
        action: "tidy",
        why,
        dest: Some(home.to_string_lossy().into_owned()),
    };
    let p = |action, why| Pick {
        action,
        why,
        dest: None,
    };
    let name = s
        .path
        .file_name()
        .map(|n| n.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    let mut out = if s.copy_of.is_some() {
        vec![p("shred", "copy"), tidy("home")]
    } else {
        match s.kind {
            Kind::Exe => vec![p("shred", "installer"), tidy("installer_keep")],
            Kind::Img if name.starts_with("screenshot") || name.starts_with("capture") => {
                vec![p("text", "screenshot"), tidy("home")]
            }
            Kind::Img => vec![tidy("home"), p("text", "maybe_text")],
            Kind::Doc | Kind::Txt => vec![p("read", "doc"), p("text", "doc"), tidy("home")],
            Kind::Folder => vec![p("zip", "folder"), p("copypath", "path")],
            Kind::Zip => vec![tidy("home"), p("copypath", "path")],
            _ => vec![tidy("home"), p("copypath", "path")],
        }
    };
    if already_home {
        out.retain(|k| k.action != "tidy");
        if out.is_empty() {
            out.push(p("copypath", "path"));
        }
    }
    out.truncate(3);
    out
}

fn norm(p: &Path) -> String {
    p.to_string_lossy()
        .replace('/', "\\")
        .trim_end_matches('\\')
        .to_lowercase()
}

/// Windows paths compare without case.
pub fn same_path(a: &Path, b: &Path) -> bool {
    norm(a) == norm(b)
}

fn inside(p: &Path, dir: &Path) -> bool {
    let (p, d) = (norm(p), norm(dir));
    !d.is_empty() && (p == d || p.starts_with(&(d + "\\")))
}

/// Why Kumo will not shred, tidy or zip `path`, as an i18n code, or None when it may.
/// `system` folders are refused with everything in them (Windows, Program Files, Teko's own);
/// `homes` only as themselves (the user folder, Desktop, Documents...), never their contents.
pub fn refuse(path: &Path, system: &[PathBuf], homes: &[PathBuf]) -> Option<&'static str> {
    if path.parent().is_none() || path.parent().is_some_and(|p| p.as_os_str().is_empty()) {
        return Some("root");
    }
    if system.iter().any(|d| inside(path, d)) {
        return Some("system");
    }
    if homes.iter().any(|d| same_path(path, d)) {
        return Some("home");
    }
    None
}

/// "IMG_2041 (1).jpg" / "notes - Copy.txt" / "notes - Copy (2).txt" -> the name it copies.
pub fn original_of(name: &str) -> Option<String> {
    let (stem, ext) = match name.rfind('.') {
        Some(i) if i > 0 => (&name[..i], &name[i..]),
        _ => (name, ""),
    };
    let mut s = stem.trim_end();
    if s.ends_with(')') {
        if let Some(i) = s.rfind(" (") {
            if s[i + 2..s.len() - 1].chars().all(|c| c.is_ascii_digit()) && s.len() > i + 3 {
                s = &s[..i];
            }
        }
    }
    let s = s.strip_suffix(" - Copy").unwrap_or(s);
    (s != stem && !s.is_empty()).then(|| format!("{s}{ext}"))
}

/// True when both files hold the same bytes (compared in chunks, never loaded whole).
pub fn same_bytes(a: &Path, b: &Path) -> bool {
    let (Ok(ma), Ok(mb)) = (fs::metadata(a), fs::metadata(b)) else {
        return false;
    };
    if !ma.is_file() || !mb.is_file() || ma.len() != mb.len() {
        return false;
    }
    let (Ok(mut fa), Ok(mut fb)) = (fs::File::open(a), fs::File::open(b)) else {
        return false;
    };
    let (mut x, mut y) = (vec![0u8; 1 << 16], vec![0u8; 1 << 16]);
    loop {
        let n = match fa.read(&mut x) {
            Ok(n) => n,
            Err(_) => return false,
        };
        if n == 0 {
            return true;
        }
        if fb.read_exact(&mut y[..n]).is_err() || x[..n] != y[..n] {
            return false;
        }
    }
}

/// The copy's original, when it sits beside `path` with the same bytes.
pub fn copy_of(path: &Path) -> Option<String> {
    let name = path.file_name()?.to_string_lossy().into_owned();
    let orig = original_of(&name)?;
    same_bytes(path, &path.with_file_name(&orig)).then_some(orig)
}

/// `name` in `dir`, or "name (2).ext", "name (3).ext"... when taken.
pub fn unique(dir: &Path, name: &str, taken: impl Fn(&Path) -> bool) -> PathBuf {
    let first = dir.join(name);
    if !taken(&first) {
        return first;
    }
    let (stem, ext) = match name.rfind('.') {
        Some(i) if i > 0 => (&name[..i], &name[i..]),
        _ => (name, ""),
    };
    (2..)
        .map(|n| dir.join(format!("{stem} ({n}){ext}")))
        .find(|p| !taken(p))
        .expect("an unused name")
}

/// Where Shred parks `path` during the undo window: hidden beside it, so it is the same drive
/// (an instant rename) and needs no rights the person lacks.
pub fn staged(path: &Path, id: u64) -> PathBuf {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    path.with_file_name(format!(".teko-shred-{id}-{name}"))
}

/// Deletes for good: a file, or a folder with everything in it. No Recycle Bin.
pub fn delete(path: &Path) -> io::Result<()> {
    if fs::symlink_metadata(path)?.is_dir() {
        fs::remove_dir_all(path)
    } else {
        fs::remove_file(path)
    }
}

/// Moves `from` into `dir` under a free name; a rename, or copy and delete across drives
/// (files only: a folder across drives is refused rather than half-copied).
pub fn move_into(from: &Path, dir: &Path) -> io::Result<PathBuf> {
    fs::create_dir_all(dir)?;
    let name = from
        .file_name()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "no name"))?
        .to_string_lossy()
        .into_owned();
    let to = unique(dir, &name, |p| p.exists());
    if fs::rename(from, &to).is_ok() {
        return Ok(to);
    }
    if from.is_dir() {
        return Err(io::Error::other("cross-drive folder"));
    }
    fs::copy(from, &to)?;
    fs::remove_file(from)?;
    Ok(to)
}

/// Zips a file or a whole folder into "<name>.zip" beside it; returns the new zip's path.
pub fn zip(path: &Path) -> io::Result<PathBuf> {
    let parent = path.parent().unwrap_or(Path::new("."));
    let stem = if path.is_dir() {
        path.file_name()
    } else {
        path.file_stem()
    }
    .map(|n| n.to_string_lossy().into_owned())
    .unwrap_or_else(|| "archive".into());
    let out = unique(parent, &format!("{stem}.zip"), |p| p.exists());
    let res = (|| {
        let mut z = zip::ZipWriter::new(fs::File::create(&out)?);
        let opt = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated)
            .large_file(true);
        let mut add = |p: &Path, rel: &str| -> io::Result<()> {
            z.start_file(rel, opt).map_err(io::Error::other)?;
            io::copy(&mut fs::File::open(p)?, &mut z)?;
            Ok(())
        };
        if path.is_dir() {
            let mut stack = vec![(path.to_path_buf(), stem.clone())];
            while let Some((dir, rel)) = stack.pop() {
                for e in fs::read_dir(&dir)? {
                    let e = e?;
                    let r = format!("{rel}/{}", e.file_name().to_string_lossy());
                    if e.file_type()?.is_dir() {
                        stack.push((e.path(), r));
                    } else {
                        add(&e.path(), &r)?;
                    }
                }
            }
        } else {
            let name = path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
            add(path, &name)?;
        }
        z.finish().map_err(io::Error::other)?.flush()
    })();
    if res.is_err() {
        let _ = fs::remove_file(&out); // never leave half a zip behind
    }
    res.map(|_| out)
}

/// The words in a text or Office file (capped), or None for other kinds or unreadable files.
pub fn text_of(path: &Path, kind: Kind) -> Option<String> {
    let mut bytes = Vec::new();
    fs::File::open(path)
        .ok()?
        .take(if kind == Kind::Txt {
            TEXT_CAP as u64
        } else {
            64 << 20
        })
        .read_to_end(&mut bytes)
        .ok()?;
    let text = match kind {
        Kind::Txt => String::from_utf8_lossy(&bytes).into_owned(),
        Kind::Doc => crate::office::extract(&ext_of(path), &bytes).ok()?,
        _ => return None,
    };
    let text = text.trim();
    if text.is_empty() {
        return None;
    }
    let mut end = text.len().min(TEXT_CAP);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    Some(text[..end].to_string())
}

/// Longest name in the ring, in characters.
pub const MAX_NAME: usize = 24;
pub const MAX_PROMPT: usize = 2000;
pub const MAX_PROGRAM: usize = 260;

/// An action the person made in Settings > Kumo. `kind` is "ai" (the prompt runs on the dropped
/// files in a small chat) or "open" (the files open with `program`). Ids are `own1`..`own6`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Own {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub prompt: String,
    pub program: String,
}

fn is_own_id(id: &str) -> bool {
    id.strip_prefix("own")
        .and_then(|n| n.parse::<usize>().ok())
        .is_some_and(|n| (1..=MAX_RING).contains(&n))
}

fn cut(s: &str, max: usize) -> String {
    s.trim()
        .chars()
        .take(max)
        .collect::<String>()
        .trim()
        .to_string()
}

/// Can the person's own action of `kind` ("ai" or "open") take a `k`? Ask AI needs something
/// the chat can read; Open with works on anything.
pub fn own_supports(kind: &str, k: Kind) -> bool {
    match kind {
        "ai" => matches!(
            k,
            Kind::Pdf | Kind::Doc | Kind::Img | Kind::Txt | Kind::Folder
        ),
        "open" => true,
        _ => false,
    }
}

/// Cleans what Settings saved for the ring: known built-ins and complete own actions only, no
/// repeats, at most `MAX_RING`; own actions not in the ring are gone (removing one deletes it);
/// names, prompts and programs are trimmed to their limits; renames only for built-ins.
pub fn tidy_ring(ring: &mut Vec<String>, own: &mut Vec<Own>, names: &mut BTreeMap<String, String>) {
    let mut seen: Vec<String> = Vec::new();
    own.retain_mut(|o| {
        o.name = cut(&o.name, MAX_NAME);
        o.prompt = cut(&o.prompt, MAX_PROMPT);
        o.program = cut(&o.program, MAX_PROGRAM);
        let whole = match o.kind.as_str() {
            "ai" => !o.prompt.is_empty(),
            "open" => !o.program.is_empty(),
            _ => false,
        };
        let keep = whole && !o.name.is_empty() && is_own_id(&o.id) && !seen.contains(&o.id);
        seen.push(o.id.clone());
        keep
    });
    let mut out: Vec<String> = Vec::new();
    for id in ring.iter() {
        let known = ACTIONS.contains(&id.as_str()) || own.iter().any(|o| &o.id == id);
        if known && !out.contains(id) && out.len() < MAX_RING {
            out.push(id.clone());
        }
    }
    if !out.iter().any(|id| id == ALWAYS) {
        // room for it: the last built-in goes (it can be added back), never an own action
        if out.len() >= MAX_RING {
            let at = out.iter().rposition(|id| ACTIONS.contains(&id.as_str()));
            out.remove(at.unwrap_or(out.len() - 1));
        }
        out.insert(0, ALWAYS.to_string());
    }
    *ring = out;
    own.retain(|o| ring.contains(&o.id));
    names.retain(|id, n| {
        *n = cut(n, MAX_NAME);
        ACTIONS.contains(&id.as_str()) && !n.is_empty()
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("teko-drop-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    fn homes() -> Homes {
        Homes {
            documents: r"C:\Users\a\Documents".into(),
            pictures: r"C:\Users\a\Pictures".into(),
            videos: r"C:\Users\a\Videos".into(),
            music: r"C:\Users\a\Music".into(),
            downloads: r"C:\Users\a\Downloads".into(),
        }
    }

    #[test]
    fn kinds_come_from_the_extension_and_folders_win() {
        assert_eq!(kind_of(Path::new("a.PDF"), false), Kind::Pdf);
        assert_eq!(kind_of(Path::new("a.docx"), false), Kind::Doc);
        assert_eq!(kind_of(Path::new("Shot.PNG"), false), Kind::Img);
        assert_eq!(kind_of(Path::new("setup.msi"), false), Kind::Exe);
        assert_eq!(kind_of(Path::new("notes.md"), false), Kind::Txt);
        assert_eq!(kind_of(Path::new("noext"), false), Kind::Other);
        assert_eq!(kind_of(Path::new("site.zip"), true), Kind::Folder);
    }

    #[test]
    fn picks_follow_the_kind_and_skip_tidy_when_already_home() {
        let h = homes();
        let see = |p: &'static str, k| Seen {
            path: Path::new(p),
            kind: k,
            copy_of: None,
        };
        let a = |v: Vec<Pick>| v.iter().map(|p| p.action).collect::<Vec<_>>();
        assert_eq!(
            a(picks(&see(r"C:\Users\a\Desktop\setup.exe", Kind::Exe), &h)),
            ["shred", "tidy"]
        );
        let t = picks(&see(r"C:\Users\a\Desktop\setup.exe", Kind::Exe), &h);
        assert_eq!(
            t[1].dest.as_deref(),
            Some(r"C:\Users\a\Downloads\Installers")
        );
        assert_eq!(
            a(picks(&see(r"C:\x\Screenshot 1.png", Kind::Img), &h)),
            ["text", "tidy"]
        );
        assert_eq!(
            a(picks(&see(r"C:\Users\a\Pictures\cat.png", Kind::Img), &h)),
            ["text"]
        );
        assert_eq!(
            a(picks(&see(r"C:\x\notes.txt", Kind::Txt), &h)),
            ["read", "text", "tidy"]
        );
        assert_eq!(
            a(picks(&see(r"C:\x\site", Kind::Folder), &h)),
            ["zip", "copypath"]
        );
        let dup = Seen {
            path: Path::new(r"C:\x\IMG (1).jpg"),
            kind: Kind::Img,
            copy_of: Some("IMG.jpg".into()),
        };
        assert_eq!(a(picks(&dup, &h)), ["shred", "tidy"]);
        assert_eq!(picks(&dup, &h)[0].why, "copy");
    }

    #[test]
    fn refuses_roots_system_folders_and_the_home_folders_themselves() {
        let sys = [
            PathBuf::from(r"C:\Windows"),
            PathBuf::from(r"C:\Program Files"),
        ];
        let home = [
            PathBuf::from(r"C:\Users\a"),
            PathBuf::from(r"C:\Users\a\Desktop"),
        ];
        assert_eq!(refuse(Path::new(r"C:\"), &sys, &home), Some("root"));
        assert_eq!(
            refuse(Path::new(r"c:\windows\System32\x.dll"), &sys, &home),
            Some("system")
        );
        assert_eq!(
            refuse(Path::new(r"C:\Program Files\App"), &sys, &home),
            Some("system")
        );
        assert_eq!(
            refuse(Path::new(r"C:\Users\A\Desktop\"), &sys, &home),
            Some("home")
        );
        assert_eq!(
            refuse(Path::new(r"C:\Users\a\Desktop\x.txt"), &sys, &home),
            None
        );
        assert_eq!(
            refuse(Path::new(r"C:\WindowsApps\x"), &sys, &home),
            None,
            "a prefix is not a parent"
        );
    }

    #[test]
    fn copies_name_their_original() {
        assert_eq!(
            original_of("IMG_2041 (1).jpg").as_deref(),
            Some("IMG_2041.jpg")
        );
        assert_eq!(
            original_of("notes - Copy.txt").as_deref(),
            Some("notes.txt")
        );
        assert_eq!(
            original_of("notes - Copy (2).txt").as_deref(),
            Some("notes.txt")
        );
        assert_eq!(original_of("folder (3)").as_deref(), Some("folder"));
        assert_eq!(original_of("report (draft).txt"), None);
        assert_eq!(original_of("plain.txt"), None);
        assert_eq!(original_of("(1).txt"), None);
    }

    #[test]
    fn a_copy_counts_only_with_the_same_bytes_beside_it() {
        let d = tmp("copy");
        fs::write(d.join("a.txt"), "same").unwrap();
        fs::write(d.join("a (1).txt"), "same").unwrap();
        fs::write(d.join("b.txt"), "one").unwrap();
        fs::write(d.join("b (1).txt"), "two").unwrap();
        assert_eq!(copy_of(&d.join("a (1).txt")).as_deref(), Some("a.txt"));
        assert_eq!(copy_of(&d.join("b (1).txt")), None);
        assert_eq!(copy_of(&d.join("a.txt")), None);
        fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn unique_names_count_up() {
        let taken = [
            PathBuf::from(r"C:\d\a.txt"),
            PathBuf::from(r"C:\d\a (2).txt"),
        ];
        let f = |p: &Path| taken.iter().any(|t| t == p);
        assert_eq!(
            unique(Path::new(r"C:\d"), "a.txt", f),
            PathBuf::from(r"C:\d\a (3).txt")
        );
        assert_eq!(unique(Path::new(r"C:\d"), "b", f), PathBuf::from(r"C:\d\b"));
    }

    #[test]
    fn shred_parks_beside_then_deletes_files_and_folders() {
        let d = tmp("shred");
        let f = d.join("x.txt");
        fs::write(&f, "x").unwrap();
        let s = staged(&f, 7);
        assert_eq!(s, d.join(".teko-shred-7-x.txt"));
        fs::rename(&f, &s).unwrap();
        delete(&s).unwrap();
        assert!(!s.exists());
        let sub = d.join("sub");
        fs::create_dir_all(sub.join("deep")).unwrap();
        fs::write(sub.join("deep").join("y"), "y").unwrap();
        delete(&sub).unwrap();
        assert!(!sub.exists());
        fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn zip_packs_a_folder_tree_and_tidy_moves_under_a_free_name() {
        let d = tmp("zip");
        let site = d.join("site");
        fs::create_dir_all(site.join("css")).unwrap();
        fs::write(site.join("index.html"), "<p>hi</p>").unwrap();
        fs::write(site.join("css").join("a.css"), "p{}").unwrap();
        let z = zip(&site).unwrap();
        assert_eq!(z, d.join("site.zip"));
        let mut a = zip::ZipArchive::new(fs::File::open(&z).unwrap()).unwrap();
        let mut names: Vec<String> = (0..a.len())
            .map(|i| a.by_index(i).unwrap().name().unwrap().to_string())
            .collect();
        names.sort();
        assert_eq!(names, ["site/css/a.css", "site/index.html"]);
        assert_eq!(
            zip(&site).unwrap(),
            d.join("site (2).zip"),
            "never overwrites"
        );
        let dest = d.join("Archive");
        fs::create_dir_all(&dest).unwrap();
        fs::write(dest.join("site.zip"), "old").unwrap();
        assert_eq!(move_into(&z, &dest).unwrap(), dest.join("site (2).zip"));
        assert!(!z.exists());
        fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn text_comes_from_text_files_and_is_capped() {
        let d = tmp("text");
        fs::write(d.join("n.txt"), "  hello  ").unwrap();
        assert_eq!(
            text_of(&d.join("n.txt"), Kind::Txt).as_deref(),
            Some("hello")
        );
        fs::write(d.join("e.txt"), "   ").unwrap();
        assert_eq!(text_of(&d.join("e.txt"), Kind::Txt), None);
        fs::write(d.join("big.txt"), "é".repeat(40_000)).unwrap();
        assert!(text_of(&d.join("big.txt"), Kind::Txt).unwrap().len() <= TEXT_CAP);
        assert_eq!(text_of(&d.join("n.txt"), Kind::Img), None);
        fs::remove_dir_all(d).unwrap();
    }

    fn own(id: &str, kind: &str) -> Own {
        Own {
            id: id.into(),
            name: format!("  {id} name  "),
            kind: kind.into(),
            prompt: "Summarize it.".into(),
            program: "code".into(),
        }
    }

    #[test]
    fn the_ring_keeps_known_unique_actions_up_to_six_and_drops_loose_own_ones() {
        let s = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        let mut names = BTreeMap::new();
        let mut ring = s(&["zip", "bogus", "zip", "shred", "own2"]);
        let mut mine = vec![own("own2", "ai"), own("own3", "open")];
        tidy_ring(&mut ring, &mut mine, &mut names);
        assert_eq!(
            ring,
            ["chat", "zip", "shred", "own2"],
            "Ask anything is always there"
        );
        assert_eq!(mine.len(), 1, "own3 is not in the ring, so it is gone");
        assert_eq!(mine[0].name, "own2 name");

        let mut ring = s(&["chat", "shred", "tidy", "zip", "copypath", "text", "own1"]);
        let mut mine = vec![own("own1", "ai")];
        tidy_ring(&mut ring, &mut mine, &mut names);
        assert_eq!(ring.len(), MAX_RING, "a seventh action never fits");
        assert!(mine.is_empty());

        // a full ring saved before Ask anything: the last built-in makes room, own actions stay
        let mut ring = s(&["shred", "tidy", "zip", "copypath", "own1", "own2"]);
        let mut mine = vec![own("own1", "open"), own("own2", "ai")];
        tidy_ring(&mut ring, &mut mine, &mut names);
        assert_eq!(ring, ["chat", "shred", "tidy", "zip", "own1", "own2"]);
        assert_eq!(mine.len(), 2);
        let mut ring = s(&["own1", "own2", "own3", "own4", "own5", "own6"]);
        let mut mine: Vec<Own> = (1..=6).map(|n| own(&format!("own{n}"), "ai")).collect();
        tidy_ring(&mut ring, &mut mine, &mut names);
        assert_eq!(ring[0], "chat");
        assert_eq!(ring.len(), MAX_RING);
        assert_eq!(
            mine.len(),
            5,
            "only when the ring holds nothing else does an own action go"
        );
    }

    #[test]
    fn half_made_own_actions_and_odd_names_are_dropped() {
        let mut names = BTreeMap::from([
            ("zip".to_string(), format!("  {}  ", "Z".repeat(40))),
            ("own1".to_string(), "x".to_string()),
            ("tidy".to_string(), "   ".to_string()),
        ]);
        let mut no_prompt = own("own1", "ai");
        no_prompt.prompt = " ".into();
        let mut no_program = own("own2", "open");
        no_program.program = String::new();
        let mut mine = vec![
            no_prompt,
            no_program,
            own("own3", "shell"),
            own("own9", "ai"),
            own("own4", "ai"),
            own("own4", "open"),
        ];
        let mut ring: Vec<String> = ["own1", "own2", "own3", "own9", "own4"]
            .iter()
            .map(|x| x.to_string())
            .collect();
        tidy_ring(&mut ring, &mut mine, &mut names);
        assert_eq!(ring, ["chat", "own4"]);
        assert_eq!(mine.len(), 1);
        assert_eq!(mine[0].kind, "ai", "the first own4 wins");
        assert_eq!(names.len(), 1);
        assert_eq!(names["zip"].chars().count(), MAX_NAME);
    }

    #[test]
    fn what_each_action_can_take() {
        assert!(
            supports("chat", Kind::Video) && supports("chat", Kind::Exe),
            "ask anything about anything"
        );
        assert!(supports("text", Kind::Img) && !supports("text", Kind::Video));
        assert!(!supports("zip", Kind::Zip));
        assert!(own_supports("ai", Kind::Pdf) && own_supports("ai", Kind::Folder));
        assert!(!own_supports("ai", Kind::Video) && !own_supports("ai", Kind::Exe));
        assert!(own_supports("open", Kind::Video) && !own_supports("run", Kind::Txt));
    }
}
