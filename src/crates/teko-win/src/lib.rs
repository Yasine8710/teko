//! Windows-only side effects for Teko: selection capture, paste, clipboard, input, foreground.
#![cfg(windows)]

pub mod audio;
pub mod autostart;
pub mod capture;
pub mod clipboard;
pub mod control;
pub mod foreground;
pub mod hang;
pub mod index;
pub mod input;
pub mod keys;
pub mod mouse;
pub mod ocr;
pub mod paste;
pub mod pcm;
pub mod pointer;
pub mod screen;
pub mod search;
pub mod sfx;
pub mod tts;
pub mod uia;

pub use capture::{capture_selection, peek_selection, CaptureError, Captured, Method};
pub use paste::{paste_rich, paste_text, PasteError};
