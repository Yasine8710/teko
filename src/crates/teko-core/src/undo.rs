//! Undo for what a voice command made (#82): the rules, kept apart from the file calls so they
//! can be tested. A plan only removes what it created: folders that did not exist before it ran
//! (and only while empty), files it wrote new (and only while they still hold what it wrote),
//! and local websites it started.

use std::path::{Path, PathBuf};

/// The folders between `base` (exclusive) and `dir` (inclusive) that `exists` says are missing,
/// outermost first: what creating `dir` would make.
pub fn missing_dirs(base: &Path, dir: &Path, exists: impl Fn(&Path) -> bool) -> Vec<PathBuf> {
    let Ok(rest) = dir.strip_prefix(base) else {
        return Vec::new();
    };
    let mut cur = base.to_path_buf();
    let mut out = Vec::new();
    for part in rest.components() {
        cur.push(part);
        if !exists(&cur) {
            out.push(cur.clone());
        }
    }
    out
}

/// A short fingerprint of a file's bytes (FNV-1a 64), so undo can tell the person changed it.
pub fn fingerprint(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |h, b| {
        (h ^ u64::from(*b)).wrapping_mul(0x0100_0000_01b3)
    })
}

/// What undo does with a file it wrote, given what is there now.
#[derive(Debug, PartialEq, Eq)]
pub enum FileUndo {
    Remove,
    /// Gone already: nothing to do.
    Gone,
    /// Changed since Teko wrote it: kept, the person's edits matter more.
    Keep,
}

pub fn file_undo(written: u64, now: Option<&[u8]>) -> FileUndo {
    match now {
        None => FileUndo::Gone,
        Some(b) if fingerprint(b) == written => FileUndo::Remove,
        Some(_) => FileUndo::Keep,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_folders_that_were_missing_are_recorded_outermost_first() {
        let base = Path::new(r"C:\Users\a\Desktop");
        let have = [r"C:\Users\a\Desktop\site"];
        let exists = |p: &Path| have.iter().any(|h| Path::new(h) == p);
        assert_eq!(
            missing_dirs(base, &base.join(r"site\css\img"), exists),
            [base.join(r"site\css"), base.join(r"site\css\img")]
        );
        assert!(missing_dirs(base, &base.join("site"), exists).is_empty());
        assert!(missing_dirs(base, Path::new(r"D:\other"), exists).is_empty());
    }

    #[test]
    fn a_file_is_removed_only_while_it_holds_what_teko_wrote() {
        let wrote = fingerprint(b"<h1>Hi</h1>");
        assert_eq!(file_undo(wrote, Some(b"<h1>Hi</h1>")), FileUndo::Remove);
        assert_eq!(file_undo(wrote, Some(b"<h1>Hi!</h1>")), FileUndo::Keep);
        assert_eq!(file_undo(wrote, None), FileUndo::Gone);
        assert_ne!(fingerprint(b"a"), fingerprint(b"b"));
    }
}
