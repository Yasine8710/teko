//! Windows-only side effects for Teko: selection capture, paste, clipboard, input, foreground.
#![cfg(windows)]

pub mod audio;
pub mod capture;
pub mod clipboard;
pub mod foreground;
pub mod input;
pub mod keys;
pub mod paste;
pub mod tts;

pub use capture::{capture_selection, CaptureError, Captured, Method};
pub use paste::{paste_text, PasteError};
