//! Clipboard save/restore and plain-text access. Every open retries: other apps hold the clipboard briefly.
use std::{thread, time::Duration};
use windows::core::w;
use windows::Win32::Foundation::{GlobalFree, HANDLE, HGLOBAL};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, EnumClipboardFormats, GetClipboardData,
    GetClipboardSequenceNumber, IsClipboardFormatAvailable, OpenClipboard,
    RegisterClipboardFormatW, SetClipboardData,
};
use windows::Win32::System::Memory::{
    GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock, GMEM_MOVEABLE,
};
use windows::Win32::System::Ole::{CF_DIB, CF_UNICODETEXT};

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

fn utf16_bytes(text: &str) -> Vec<u8> {
    text.encode_utf16()
        .chain(Some(0))
        .flat_map(|w| w.to_le_bytes())
        .collect()
}

/// Replaces the clipboard with `text` as CF_UNICODETEXT.
pub fn set_text(text: &str) -> Result<(), ClipError> {
    let bytes = utf16_bytes(text);
    let _open = open()?;
    unsafe { EmptyClipboard() }.map_err(|_| ClipError::Write)?;
    put(CF_UNICODETEXT.0 as u32, &bytes)
}

/// The "HTML Format" document around `fragment`: a header of byte offsets (UTF-8), then the HTML.
pub fn cf_html(fragment: &str) -> String {
    const PRE: &str = "<html><body><!--StartFragment-->";
    const POST: &str = "<!--EndFragment--></body></html>";
    let head = |a: usize, b: usize, c: usize, d: usize| {
        format!("Version:0.9\r\nStartHTML:{a:010}\r\nEndHTML:{b:010}\r\nStartFragment:{c:010}\r\nEndFragment:{d:010}\r\n")
    };
    let start = head(0, 0, 0, 0).len();
    let frag = start + PRE.len();
    let end_frag = frag + fragment.len();
    let end = end_frag + POST.len();
    format!("{}{PRE}{fragment}{POST}", head(start, end, frag, end_frag))
}

/// Replaces the clipboard with `text`, plus `html` for apps that paste formatting (Word, mail, docs).
pub fn set_text_html(text: &str, html: &str) -> Result<(), ClipError> {
    let bytes = utf16_bytes(text);
    let _open = open()?;
    unsafe { EmptyClipboard() }.map_err(|_| ClipError::Write)?;
    put(CF_UNICODETEXT.0 as u32, &bytes)?;
    let format = unsafe { RegisterClipboardFormatW(w!("HTML Format")) };
    if format != 0 {
        let mut doc = cf_html(html).into_bytes();
        doc.push(0);
        put(format, &doc)?;
    }
    Ok(())
}

/// A 24-bit bottom-up DIB (the clipboard's classic picture format) from top-down BGRA pixels.
fn dib(width: u32, height: u32, bgra: &[u8]) -> Vec<u8> {
    let (w, h) = (width as usize, height as usize);
    let stride = (w * 3 + 3) & !3;
    let mut out = Vec::with_capacity(40 + stride * h);
    out.extend_from_slice(&40u32.to_le_bytes());
    out.extend_from_slice(&(width as i32).to_le_bytes());
    out.extend_from_slice(&(height as i32).to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&24u16.to_le_bytes());
    out.extend_from_slice(&[0; 24]); // BI_RGB, size, resolution, colours
    for row in (0..h).rev() {
        for px in bgra[row * w * 4..(row + 1) * w * 4].as_chunks::<4>().0 {
            out.extend_from_slice(&px[..3]);
        }
        out.resize(out.len() + stride - w * 3, 0);
    }
    out
}

/// Replaces the clipboard with a picture: a DIB for every app, plus "PNG" for the ones that prefer it.
pub fn set_image(width: u32, height: u32, bgra: &[u8], png: &[u8]) -> Result<(), ClipError> {
    if bgra.len() != width as usize * height as usize * 4 || width == 0 || height == 0 {
        return Err(ClipError::Write);
    }
    let dib = dib(width, height, bgra);
    let _open = open()?;
    unsafe { EmptyClipboard() }.map_err(|_| ClipError::Write)?;
    put(CF_DIB.0 as u32, &dib)?;
    let png_format = unsafe { RegisterClipboardFormatW(w!("PNG")) };
    if png_format != 0 {
        let _ = put(png_format, png);
    }
    Ok(())
}

/// Whether the app that copied asked clipboard tools not to keep it (password managers do):
/// the "ExcludeClipboardContentFromMonitorProcessing" format, or "CanIncludeInClipboardHistory"
/// set to 0. Read-only.
pub fn marked_private() -> bool {
    let exclude =
        unsafe { RegisterClipboardFormatW(w!("ExcludeClipboardContentFromMonitorProcessing")) };
    if exclude != 0 && unsafe { IsClipboardFormatAvailable(exclude) }.is_ok() {
        return true;
    }
    let history = unsafe { RegisterClipboardFormatW(w!("CanIncludeInClipboardHistory")) };
    if history == 0 || unsafe { IsClipboardFormatAvailable(history) }.is_err() {
        return false;
    }
    let Ok(_open) = open() else {
        return true; // unsure: treat as private
    };
    let bytes = unsafe { GetClipboardData(history) }
        .ok()
        .and_then(read_global);
    bytes.is_none_or(|b| b.get(..4).is_some_and(|d| d == [0, 0, 0, 0]))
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
    #[test]
    fn cf_html_offsets_point_at_the_document_and_the_fragment() {
        let frag = "<p>caf\u{e9} <strong>bold</strong></p>";
        let doc = super::cf_html(frag);
        let num = |k: &str| -> usize {
            let at = doc.find(k).unwrap() + k.len();
            doc[at..at + 10].parse().unwrap()
        };
        assert_eq!(&doc[num("StartFragment:")..num("EndFragment:")], frag);
        assert!(doc[num("StartHTML:")..].starts_with("<html>"));
        assert_eq!(num("EndHTML:"), doc.len());
    }

    use super::*;

    #[test]
    fn dib_is_bottom_up_bgr_with_padded_rows() {
        // 3 x 2: the top row is red, the bottom row is blue (BGRA).
        let mut px = Vec::new();
        for _ in 0..3 {
            px.extend_from_slice(&[0, 0, 255, 255]);
        }
        for _ in 0..3 {
            px.extend_from_slice(&[255, 0, 0, 255]);
        }
        let d = dib(3, 2, &px);
        assert_eq!(d.len(), 40 + 12 * 2); // 9 pixel bytes padded to 12 per row
        assert_eq!(
            &d[40..43],
            &[255, 0, 0],
            "first stored row is the bottom one"
        );
        assert_eq!(&d[40 + 9..40 + 12], &[0, 0, 0], "row padding");
        assert_eq!(&d[40 + 12..40 + 15], &[0, 0, 255]);
    }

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
