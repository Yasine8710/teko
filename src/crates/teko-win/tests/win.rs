//! Integration tests against a Win32 EDIT window this process creates. Input only ever goes to that
//! window: every SendInput path is behind `own_foreground`, and teko-win itself refuses to type
//! unless the target is still the foreground window. The real clipboard is saved and restored.
#![cfg(windows)]

use std::sync::{mpsc, Mutex, MutexGuard};
use std::thread::{self, JoinHandle};
use std::time::Duration;
use teko_win::clipboard::{self, Saved};
use teko_win::{capture, foreground, paste_text, Method, PasteError};
use windows::core::{w, HSTRING};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};
use windows::Win32::System::DataExchange::RegisterClipboardFormatW;
use windows::Win32::System::LibraryLoader::LoadLibraryW;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Input::KeyboardAndMouse::SetFocus;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Serialises tests (clipboard, and windows that could take the foreground) and puts the owner's clipboard back afterwards.
struct ClipGuard {
    saved: Saved,
    _lock: MutexGuard<'static, ()>,
}
static CLIP: Mutex<()> = Mutex::new(());
fn clip_guard() -> ClipGuard {
    let lock = CLIP.lock().unwrap_or_else(|e| e.into_inner());
    ClipGuard {
        saved: clipboard::save().expect("save real clipboard"),
        _lock: lock,
    }
}
impl Drop for ClipGuard {
    fn drop(&mut self) {
        clipboard::restore(&self.saved).expect("restore real clipboard");
    }
}

struct TestWin {
    hwnd: isize,
    tid: u32,
    join: Option<JoinHandle<()>>,
}

const RICH: bool = true; // RICHEDIT50W: has a UIA TextPattern
const PLAIN: bool = false; // EDIT (what WinForms TextBox wraps): no TextPattern, so clipboard fallback

/// A top-level edit window holding `text` with `sel` selected, pumping messages on its own thread.
fn test_win(rich: bool, text: &str, sel: (usize, usize)) -> TestWin {
    let text = HSTRING::from(text);
    let (tx, rx) = mpsc::channel();
    let join = thread::spawn(move || unsafe {
        LoadLibraryW(w!("Msftedit.dll")).expect("load RichEdit");
        let h = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            if rich { w!("RICHEDIT50W") } else { w!("EDIT") },
            &text,
            WS_OVERLAPPEDWINDOW | WS_VISIBLE | WINDOW_STYLE((ES_NOHIDESEL | ES_MULTILINE) as u32),
            40,
            40,
            420,
            90,
            None,
            None,
            None,
            None,
        )
        .expect("create test EDIT");
        SendMessageW(
            h,
            0x00B1, // EM_SETSEL
            Some(WPARAM(sel.0)),
            Some(LPARAM(sel.1 as isize)),
        );
        let _ = SetFocus(Some(h));
        tx.send((h.0 as isize, GetCurrentThreadId())).unwrap();
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        let _ = DestroyWindow(h);
    });
    let (hwnd, tid) = rx.recv().unwrap();
    TestWin {
        hwnd,
        tid,
        join: Some(join),
    }
}

impl TestWin {
    fn text(&self) -> String {
        let mut buf = [0u16; 256];
        let n = unsafe { GetWindowTextW(HWND(self.hwnd as *mut _), &mut buf) };
        String::from_utf16_lossy(&buf[..n as usize])
    }
}
impl Drop for TestWin {
    fn drop(&mut self) {
        let _ = unsafe { PostThreadMessageW(self.tid, WM_QUIT, WPARAM(0), LPARAM(0)) };
        let _ = self.join.take().map(JoinHandle::join);
    }
}

/// The only gate in front of SendInput: abort unless our own window is in front.
fn own_foreground(win: &TestWin) {
    foreground::restore(win.hwnd, Duration::from_millis(500));
    assert_eq!(
        foreground::get(),
        win.hwnd,
        "test window is not the foreground window; refusing to send input to another app"
    );
}

fn com() {
    let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
}

fn fmt(name: &str) -> u32 {
    unsafe { RegisterClipboardFormatW(&HSTRING::from(name)) }
}

fn utf16z(s: &str) -> Vec<u8> {
    s.encode_utf16()
        .chain(Some(0))
        .flat_map(|w| w.to_le_bytes())
        .collect()
}

#[test]
fn save_restore_keeps_text_html_rtf_files_and_image() {
    let _g = clip_guard();
    // DROPFILES header (pFiles = 20, fWide = 1), then a double-NUL-terminated wide list.
    let mut drop_files = vec![20, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0];
    drop_files.extend(utf16z("C:\\teko-test.txt"));
    drop_files.extend([0, 0]);
    // BITMAPINFOHEADER for a 1x1 32 bpp image, then its one pixel.
    let mut dib = vec![0u8; 44];
    dib[0] = 40;
    dib[4] = 1;
    dib[8] = 1;
    dib[12] = 1;
    dib[14] = 32;
    dib[40..].copy_from_slice(&[1, 2, 3, 0]);
    let original = Saved(vec![
        (13, utf16z("teko clip")),
        (fmt("HTML Format"), b"Version:0.9\r\n<b>teko</b>\0".to_vec()),
        (fmt("Rich Text Format"), b"{\\rtf1 teko}\0".to_vec()),
        (15, drop_files),
        (8, dib),
    ]);
    clipboard::restore(&original).unwrap();

    let saved = clipboard::save().unwrap();
    clipboard::set_text("overwritten").unwrap();
    clipboard::restore(&saved).unwrap();

    let back = clipboard::save().unwrap();
    for (f, bytes) in &original.0 {
        let got = back.0.iter().find(|(g, _)| g == f).map(|(_, b)| b);
        let got = got.unwrap_or_else(|| panic!("format {f} lost"));
        assert!(got.starts_with(bytes), "format {f} changed");
    }
    assert_eq!(clipboard::get_text().unwrap().as_deref(), Some("teko clip"));
}

#[test]
fn text_round_trips_and_bumps_sequence() {
    let _g = clip_guard();
    let before = clipboard::sequence();
    clipboard::set_text("héllo – 世界 🙂").unwrap();
    assert_ne!(clipboard::sequence(), before);
    assert_eq!(
        clipboard::get_text().unwrap().as_deref(),
        Some("héllo – 世界 🙂")
    );
    clipboard::restore(&Saved::default()).unwrap();
    assert_eq!(clipboard::get_text().unwrap(), None);
}

#[test]
fn uia_reads_the_selection_of_our_edit() {
    let _g = clip_guard();
    com();
    let win = test_win(RICH, "hello brave world", (6, 11));
    assert_eq!(capture::uia_selection(win.hwnd).as_deref(), Some("brave"));
}

#[test]
fn uia_reports_empty_selection_as_empty_text() {
    let _g = clip_guard();
    com();
    let win = test_win(RICH, "hello brave world", (3, 3));
    assert_eq!(capture::uia_selection(win.hwnd).as_deref(), Some(""));
}

#[test]
fn process_name_of_our_window_is_this_test_binary() {
    let _g = clip_guard();
    let win = test_win(PLAIN, "x", (0, 0));
    let name = foreground::process_name(win.hwnd).unwrap();
    let exe = std::env::current_exe().unwrap();
    assert_eq!(name, exe.file_name().unwrap().to_str().unwrap());
    assert_eq!(foreground::process_name(0), None);
}

#[test]
fn paste_into_gone_window_fails_and_leaves_text_on_clipboard() {
    let _g = clip_guard();
    let dead = test_win(PLAIN, "x", (0, 0)).hwnd; // dropped here, so the window is destroyed
    assert!(!foreground::restore(dead, Duration::from_millis(50)));
    assert_eq!(paste_text(dead, "answer"), Err(PasteError::Foreground));
    assert_eq!(clipboard::get_text().unwrap().as_deref(), Some("answer"));
}

#[test]
fn capture_and_paste_round_trip_in_our_window() {
    let _g = clip_guard();
    let win = test_win(RICH, "hello brave world", (6, 11));
    own_foreground(&win);
    clipboard::set_text("owner clip").unwrap();

    let got = teko_win::capture_selection(Duration::from_secs(2)).unwrap();
    assert_eq!(
        (got.text.as_str(), got.hwnd, got.method),
        ("brave", win.hwnd, Method::Uia)
    );

    own_foreground(&win);
    assert_eq!(capture::copy_selection(win.hwnd).unwrap(), "brave");
    assert_eq!(
        clipboard::get_text().unwrap().as_deref(),
        Some("owner clip")
    );

    own_foreground(&win);
    paste_text(win.hwnd, "bold").unwrap();
    assert_eq!(win.text(), "hello bold world");
    assert_eq!(
        clipboard::get_text().unwrap().as_deref(),
        Some("owner clip")
    );
}

#[test]
fn empty_selection_captures_empty_text_not_an_error() {
    let _g = clip_guard();
    let win = test_win(PLAIN, "hello", (2, 2));
    own_foreground(&win);
    clipboard::set_text("owner clip").unwrap();
    let got = teko_win::capture_selection(Duration::from_secs(2)).unwrap();
    // EDIT has no TextPattern: Ctrl+C ran, the sequence number did not move, so nothing was selected.
    assert_eq!((got.text.as_str(), got.method), ("", Method::Clipboard));
    assert_eq!(
        clipboard::get_text().unwrap().as_deref(),
        Some("owner clip")
    );
}

#[test]
fn uia_empty_selection_is_trusted_without_ctrl_c() {
    let _g = clip_guard();
    let win = test_win(RICH, "hello brave world", (3, 3));
    own_foreground(&win);
    clipboard::set_text("owner clip").unwrap();
    let before = clipboard::sequence();
    let got = teko_win::capture_selection(Duration::from_secs(2)).unwrap();
    assert_eq!((got.text.as_str(), got.method), ("", Method::Uia));
    assert_eq!(clipboard::sequence(), before, "Ctrl+C must not run");
}

#[test]
fn our_own_window_is_not_elevated_so_input_is_allowed() {
    let _g = clip_guard();
    let win = test_win(PLAIN, "x", (0, 0));
    assert_eq!(foreground::is_elevated(win.hwnd), Some(false));
    assert!(!foreground::input_blocked(win.hwnd));
    assert_eq!(foreground::is_elevated(0), None);
}

#[test]
fn plain_edit_falls_back_to_clipboard_and_restores_it() {
    let _g = clip_guard();
    let win = test_win(PLAIN, "hello brave world", (6, 11));
    own_foreground(&win);
    clipboard::set_text("owner clip").unwrap();
    let got = teko_win::capture_selection(Duration::from_secs(2)).unwrap();
    assert_eq!(
        (got.text.as_str(), got.method),
        ("brave", Method::Clipboard)
    );
    assert_eq!(
        clipboard::get_text().unwrap().as_deref(),
        Some("owner clip")
    );
}
