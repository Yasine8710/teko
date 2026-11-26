//! Selection capture: UI Automation first, then Ctrl+C with the clipboard saved and restored.
use crate::{clipboard, foreground, input};
use std::{
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED,
};
use windows::Win32::UI::Accessibility::{
    CUIAutomation, IUIAutomation, IUIAutomationTextPattern, UIA_TextPatternId,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Method {
    Uia,
    Clipboard,
}

/// `text` may be empty: then the caller shows the Ask box. Never send an empty prompt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Captured {
    pub text: String,
    pub hwnd: isize,
    pub method: Method,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CaptureError {
    /// The whole capture took longer than the timeout (a hung app). Teko stays responsive.
    Timeout,
    /// The target runs as administrator and Teko does not, so Windows would drop our Ctrl+C.
    Elevated,
    Clipboard(clipboard::ClipError),
    Input(input::InputError),
}

/// How long the user may keep holding the shortcut's modifiers before Ctrl+C is sent. It polls, so
/// a quick release costs nothing; a slow one (someone holding Ctrl+Alt+R "to be sure") used to
/// fail after 600 ms with "keys held".
const MODIFIER_WAIT: Duration = Duration::from_millis(2500);
/// How long the target app gets to answer Ctrl+C.
const COPY_WAIT: Duration = Duration::from_millis(400);

/// Captures the selection of the foreground window on a dedicated COM thread.
pub fn capture_selection(timeout: Duration) -> Result<Captured, CaptureError> {
    let hwnd = foreground::get();
    let (tx, rx) = mpsc::channel();
    // On timeout the worker finishes on its own and still restores the clipboard.
    thread::spawn(move || {
        let _ = tx.send(with_com(|| capture_on_thread(hwnd)));
    });
    rx.recv_timeout(timeout)
        .unwrap_or(Err(CaptureError::Timeout))
}

fn with_com<T>(f: impl FnOnce() -> T) -> T {
    let inited = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok();
    let out = f();
    if inited {
        unsafe { CoUninitialize() };
    }
    out
}

fn capture_on_thread(hwnd: isize) -> Result<Captured, CaptureError> {
    // An empty UIA selection is trusted: Ctrl+C there copies the whole line in VS Code and others.
    if let Some(text) = uia_selection(0) {
        return Ok(Captured {
            text,
            hwnd,
            method: Method::Uia,
        });
    }
    if foreground::input_blocked(hwnd) {
        return Err(CaptureError::Elevated);
    }
    let text = copy_selection(hwnd)?;
    Ok(Captured {
        text,
        hwnd,
        method: Method::Clipboard,
    })
}

/// The selected text of the focused element by UI Automation only: it reads, sends no keys and
/// never touches the clipboard. None when the app has no readable selection (then nothing happens).
pub fn peek_selection() -> Option<String> {
    with_com(|| uia_selection(0)).filter(|t| !t.trim().is_empty())
}

/// Selected text through UIA TextPattern. `hwnd` 0 means the focused element.
/// None when the element has no TextPattern. The calling thread must have COM initialised.
pub fn uia_selection(hwnd: isize) -> Option<String> {
    unsafe {
        let uia: IUIAutomation =
            CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).ok()?;
        let el = if hwnd == 0 {
            uia.GetFocusedElement().ok()?
        } else {
            uia.ElementFromHandle(foreground::hwnd(hwnd)).ok()?
        };
        let pattern: IUIAutomationTextPattern = el.GetCurrentPatternAs(UIA_TextPatternId).ok()?;
        let ranges = pattern.GetSelection().ok()?;
        let mut text = String::new();
        for i in 0..ranges.Length().ok()? {
            if let Ok(t) = ranges.GetElement(i).and_then(|r| r.GetText(-1)) {
                text.push_str(&t.to_string());
            }
        }
        Some(text)
    }
}

/// The clipboard method alone: Ctrl+C into `hwnd` (only if it is still foreground),
/// read the fresh text, put the old clipboard back. Empty when nothing was copied.
pub fn copy_selection(hwnd: isize) -> Result<String, CaptureError> {
    let saved = clipboard::save().map_err(CaptureError::Clipboard)?;
    let before = clipboard::sequence();
    let sent = input::send_ctrl_key(input::VK_C, hwnd, MODIFIER_WAIT);
    let mut text = String::new();
    if sent.is_ok() && wait_sequence_change(before, COPY_WAIT) {
        text = clipboard::get_text().ok().flatten().unwrap_or_default();
    }
    // Only restore when we changed it, so a copy that never happened cannot clobber anything.
    if clipboard::sequence() != before {
        clipboard::restore(&saved).map_err(CaptureError::Clipboard)?;
    }
    sent.map_err(CaptureError::Input)?;
    Ok(text)
}

fn wait_sequence_change(before: u32, timeout: Duration) -> bool {
    let end = Instant::now() + timeout;
    while clipboard::sequence() == before {
        if Instant::now() >= end {
            return false;
        }
        thread::sleep(Duration::from_millis(5));
    }
    // The app may write several formats in a row; give it a moment to finish.
    thread::sleep(Duration::from_millis(20));
    true
}
