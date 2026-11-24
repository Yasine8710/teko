//! Start with Windows: one value under `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`.
//! The registry is the truth (the user may also turn it off in Task Manager), so the setting is
//! read from it and not kept in settings.json.

use std::path::Path;
use windows::core::HSTRING;
use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_MORE_DATA, ERROR_SUCCESS};
use windows::Win32::System::Registry::{
    RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW, HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_SZ,
};

pub const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
pub const VALUE: &str = "Teko";

/// The command Windows runs at sign-in: the exe, quoted, because Program Files has a space.
/// Teko needs no arguments: it has no main window, only a tray icon.
pub fn command(exe: &Path) -> String {
    format!("\"{}\"", exe.display())
}

fn os(what: &str, code: windows::Win32::Foundation::WIN32_ERROR) -> String {
    format!("{what} failed (error {})", code.0)
}

/// The string stored under `key`\`name` for the current user, None when it is not there.
pub fn get(key: &str, name: &str) -> Result<Option<String>, String> {
    let (key, name) = (HSTRING::from(key), HSTRING::from(name));
    let mut size = 0u32;
    // First ask how big the value is, then read it.
    let first = unsafe {
        // SAFETY: only `size` is written; no data pointer is given.
        RegGetValueW(
            HKEY_CURRENT_USER,
            &key,
            &name,
            RRF_RT_REG_SZ,
            None,
            None,
            Some(&mut size),
        )
    };
    if first == ERROR_FILE_NOT_FOUND {
        return Ok(None);
    }
    if first != ERROR_SUCCESS && first != ERROR_MORE_DATA {
        return Err(os("Reading the startup entry", first));
    }
    let mut buf = vec![0u16; (size as usize).div_ceil(2)];
    let second = unsafe {
        // SAFETY: `buf` holds at least `size` bytes and `size` is the length we pass.
        RegGetValueW(
            HKEY_CURRENT_USER,
            &key,
            &name,
            RRF_RT_REG_SZ,
            None,
            Some(buf.as_mut_ptr().cast()),
            Some(&mut size),
        )
    };
    if second != ERROR_SUCCESS {
        return Err(os("Reading the startup entry", second));
    }
    let chars = (size as usize / 2).min(buf.len());
    let text = String::from_utf16_lossy(&buf[..chars]);
    Ok(Some(text.trim_end_matches('\0').to_string()))
}

pub fn set(key: &str, name: &str, data: &str) -> Result<(), String> {
    let wide: Vec<u16> = data.encode_utf16().chain(std::iter::once(0)).collect();
    let code = unsafe {
        // SAFETY: `wide` is a NUL-terminated UTF-16 string and its byte length is passed.
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            &HSTRING::from(key),
            &HSTRING::from(name),
            REG_SZ.0,
            Some(wide.as_ptr().cast()),
            (wide.len() * 2) as u32,
        )
    };
    if code == ERROR_SUCCESS {
        Ok(())
    } else {
        Err(os("Saving the startup entry", code))
    }
}

pub fn delete(key: &str, name: &str) -> Result<(), String> {
    let code = unsafe {
        // SAFETY: plain strings, no pointers kept.
        RegDeleteKeyValueW(HKEY_CURRENT_USER, &HSTRING::from(key), &HSTRING::from(name))
    };
    if code == ERROR_SUCCESS || code == ERROR_FILE_NOT_FOUND {
        Ok(())
    } else {
        Err(os("Removing the startup entry", code))
    }
}

/// On only when the entry starts this very exe: an entry left by a moved or old install does not
/// count, and turning it on again repairs it.
pub fn is_enabled(key: &str, name: &str, exe: &Path) -> bool {
    matches!(get(key, name), Ok(Some(v)) if v.eq_ignore_ascii_case(&command(exe)))
}

pub fn set_enabled(key: &str, name: &str, exe: &Path, on: bool) -> Result<(), String> {
    if on {
        set(key, name, &command(exe))
    } else {
        delete(key, name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::System::Registry::RegDeleteKeyW;

    /// A throwaway key under HKCU\Software so the real Run key is never touched.
    struct Scratch(String);

    impl Scratch {
        fn new(tag: &str) -> Self {
            Self(format!(r"Software\TekoTest\{tag}-{}", std::process::id()))
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            unsafe {
                // SAFETY: plain string argument; the key is ours and empty by now.
                let _ = RegDeleteKeyW(HKEY_CURRENT_USER, &HSTRING::from(self.0.as_str()));
            }
        }
    }

    #[test]
    fn the_command_quotes_the_path() {
        assert_eq!(
            command(Path::new(r"C:\Program Files\Teko\teko.exe")),
            r#""C:\Program Files\Teko\teko.exe""#
        );
    }

    #[test]
    fn set_get_delete_round_trip_with_unicode() {
        let s = Scratch::new("roundtrip");
        assert_eq!(get(&s.0, "V").unwrap(), None);
        set(&s.0, "V", r"C:\Users\Zoë\teko.exe").unwrap();
        assert_eq!(
            get(&s.0, "V").unwrap().as_deref(),
            Some(r"C:\Users\Zoë\teko.exe")
        );
        set(&s.0, "V", "second").unwrap();
        assert_eq!(
            get(&s.0, "V").unwrap().as_deref(),
            Some("second"),
            "set replaces"
        );
        delete(&s.0, "V").unwrap();
        assert_eq!(get(&s.0, "V").unwrap(), None);
        delete(&s.0, "V").unwrap();
    }

    #[test]
    fn enabled_means_this_exe_and_a_stale_entry_does_not_count() {
        let s = Scratch::new("enabled");
        let here = Path::new(r"C:\Apps\Teko\teko.exe");
        let moved = Path::new(r"D:\Old\teko.exe");
        assert!(!is_enabled(&s.0, "Teko", here));
        set_enabled(&s.0, "Teko", moved, true).unwrap();
        assert!(
            !is_enabled(&s.0, "Teko", here),
            "an entry for another exe is not this install"
        );
        set_enabled(&s.0, "Teko", here, true).unwrap();
        assert!(is_enabled(&s.0, "Teko", here));
        assert!(
            is_enabled(&s.0, "Teko", Path::new(r"c:\apps\teko\TEKO.EXE")),
            "paths are case-blind"
        );
        set_enabled(&s.0, "Teko", here, false).unwrap();
        assert!(!is_enabled(&s.0, "Teko", here));
    }

    #[test]
    fn a_long_value_reads_back_whole() {
        let s = Scratch::new("long");
        let long = format!("\"C:\\{}\\teko.exe\"", "folder\\".repeat(60));
        set(&s.0, "V", &long).unwrap();
        assert_eq!(get(&s.0, "V").unwrap().as_deref(), Some(long.as_str()));
        delete(&s.0, "V").unwrap();
    }
}
