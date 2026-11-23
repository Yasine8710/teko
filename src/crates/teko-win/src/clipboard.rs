//! Clipboard save/restore and plain-text access. Every open retries: other apps hold the clipboard briefly.
use std::{thread, time::Duration};
use windows::Win32::Foundation::{GlobalFree, HANDLE, HGLOBAL};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, EnumClipboardFormats, GetClipboardData,
    GetClipboardSequenceNumber, IsClipboardFormatAvailable, OpenClipboard, SetClipboardData,
};
use windows::Win32::System::Memory::{
    GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock, GMEM_MOVEABLE,
};
use windows::Win32::System::Ole::CF_UNICODETEXT;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClipError {
    /// Another app kept the clipboard open through every retry.
    Busy,
    /// Allocating or writing clipboard memory failed.
    Write,
}

/// A snapshot of every memory-backed clipboard format.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Saved(pub Vec<(u32, Vec<u8>)>);

struct Open;
impl Drop for Open {
    fn drop(&mut self) {
        let _ = unsafe { CloseClipboard() };
    }
}

fn open() -> Result<Open, ClipError> {
    for _ in 0..20 {
        if unsafe { OpenClipboard(None) }.is_ok() {
            return Ok(Open);
        }
        thread::sleep(Duration::from_millis(10));
    }
    Err(ClipError::Busy)
}

/// Changes every time any app writes the clipboard.
pub fn sequence() -> u32 {
    unsafe { GetClipboardSequenceNumber() }
}

/// Formats whose handle is a GDI object or owner-drawn, not an HGLOBAL, so their bytes cannot be copied.
/// shortcut: metafiles and palettes are dropped; CF_BITMAP comes back synthesised from CF_DIB.
pub fn is_copyable(fmt: u32) -> bool {
    !matches!(
        fmt,
        2 | 3 | 9 | 14 | 0x80 | 0x82 | 0x83 | 0x8E | 0x300..=0x3FF
    )
}

fn read_global(h: HANDLE) -> Option<Vec<u8>> {
    let g = HGLOBAL(h.0);
    unsafe {
        let size = GlobalSize(g);
        let p = GlobalLock(g) as *const u8;
        if p.is_null() {
            return None;
        }
        let bytes = std::slice::from_raw_parts(p, size).to_vec();
        let _ = GlobalUnlock(g);
        Some(bytes)
    }
}

/// Caller must hold the clipboard open. On success the clipboard owns the memory.
fn put(fmt: u32, bytes: &[u8]) -> Result<(), ClipError> {
    unsafe {
        let g = GlobalAlloc(GMEM_MOVEABLE, bytes.len().max(1)).map_err(|_| ClipError::Write)?;
        let p = GlobalLock(g) as *mut u8;
        if p.is_null() {
            let _ = GlobalFree(Some(g));
            return Err(ClipError::Write);
        }
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), p, bytes.len());
        let _ = GlobalUnlock(g);
        if SetClipboardData(fmt, Some(HANDLE(g.0))).is_err() {
            let _ = GlobalFree(Some(g));
            return Err(ClipError::Write);
        }
    }
    Ok(())
}

/// Copies every copyable format (text, HTML Format, RTF, CF_HDROP, CF_DIB/CF_DIBV5, app formats...).
pub fn save() -> Result<Saved, ClipError> {
    let _open = open()?;
    let mut out = Vec::new();
    let mut fmt = 0;
    loop {
        fmt = unsafe { EnumClipboardFormats(fmt) };
        if fmt == 0 {
            break;
        }
        if !is_copyable(fmt) {
            continue;
        }
        if let Some(bytes) = unsafe { GetClipboardData(fmt) }.ok().and_then(read_global) {
            out.push((fmt, bytes));
        }
    }
    Ok(Saved(out))
}

/// Replaces the clipboard with the snapshot (an empty snapshot leaves it empty).
pub fn restore(saved: &Saved) -> Result<(), ClipError> {
    let _open = open()?;
    unsafe { EmptyClipboard() }.map_err(|_| ClipError::Write)?;
    // Keep going on one bad format so the rest still come back.
    let mut res = Ok(());
    for (fmt, bytes) in &saved.0 {
        if let Err(e) = put(*fmt, bytes) {
            res = Err(e);
        }
    }
    res
}

/// Replaces the clipboard with `text` as CF_UNICODETEXT.
pub fn set_text(text: &str) -> Result<(), ClipError> {
    let wide: Vec<u16> = text.encode_utf16().chain(Some(0)).collect();
    let bytes: Vec<u8> = wide.iter().flat_map(|w| w.to_le_bytes()).collect();
    let _open = open()?;
    unsafe { EmptyClipboard() }.map_err(|_| ClipError::Write)?;
    put(CF_UNICODETEXT.0 as u32, &bytes)
}

/// Clipboard text, or None when there is no text format.
pub fn get_text() -> Result<Option<String>, ClipError> {
    let _open = open()?;
    let fmt = CF_UNICODETEXT.0 as u32;
    if unsafe { IsClipboardFormatAvailable(fmt) }.is_err() {
        return Ok(None);
    }
    let bytes = unsafe { GetClipboardData(fmt) }.ok().and_then(read_global);
    Ok(bytes.map(|b| utf16_until_nul(&b)))
}

fn utf16_until_nul(bytes: &[u8]) -> String {
    let wide: Vec<u16> = bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|c| u16::from_le_bytes(*c))
        .take_while(|&w| w != 0)
        .collect();
    String::from_utf16_lossy(&wide)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gdi_handle_formats_are_not_copied() {
        for f in [2, 3, 9, 14, 0x82, 0x300] {
            assert!(!is_copyable(f), "{f}");
        }
        for f in [1, 8, 13, 15, 17, 0xC0FF] {
            assert!(is_copyable(f), "{f}");
        }
    }

    #[test]
    fn utf16_stops_at_nul_and_ignores_odd_tail() {
        let mut b: Vec<u8> = "hé".encode_utf16().flat_map(|w| w.to_le_bytes()).collect();
        b.extend([0, 0, b'x', 0, 7]);
        assert_eq!(utf16_until_nul(&b), "hé");
    }
}
