//! Paste text into a remembered window with the clipboard saved and restored.
use crate::{clipboard, foreground, input};
use std::{thread, time::Duration};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PasteError {
    /// The window could not be brought back. The text is left on the clipboard:
    /// show "Copied. Paste it with Ctrl+V".
    Foreground,
    /// The target runs as administrator and Teko does not. The text is left on the clipboard.
    Elevated,
    /// Ctrl+V could not be sent. The text is left on the clipboard too.
    Input(input::InputError),
    Clipboard(clipboard::ClipError),
}

const FOREGROUND_WAIT: Duration = Duration::from_millis(300);
const MODIFIER_WAIT: Duration = Duration::from_millis(600);
/// Apps read the clipboard while handling Ctrl+V, after SendInput returns.
/// shortcut: fixed delay; a slow app can paste the restored clipboard instead. Raise if live tests show it.
const PASTE_SETTLE: Duration = Duration::from_millis(200);

pub fn paste_text(hwnd: isize, text: &str) -> Result<(), PasteError> {
    paste_rich(hwnd, text, None)
}

/// Like `paste_text`, with `html` beside the text for apps that paste formatting.
pub fn paste_rich(hwnd: isize, text: &str, html: Option<&str>) -> Result<(), PasteError> {
    let set = || {
        match html {
            Some(h) => clipboard::set_text_html(text, h),
            None => clipboard::set_text(text),
        }
        .map_err(PasteError::Clipboard)
    };
    if foreground::input_blocked(hwnd) {
        set()?;
        return Err(PasteError::Elevated);
    }
    if !foreground::restore(hwnd, FOREGROUND_WAIT) {
        set()?;
        return Err(PasteError::Foreground);
    }
    let saved = clipboard::save().map_err(PasteError::Clipboard)?;
    set()?;
    input::send_ctrl_key(input::VK_V, hwnd, MODIFIER_WAIT).map_err(PasteError::Input)?;
    thread::sleep(PASTE_SETTLE);
    clipboard::restore(&saved).map_err(PasteError::Clipboard)
}
