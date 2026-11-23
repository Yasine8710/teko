//! Pebble, the Teko mascot: rasterising and its native window.
pub mod render;
#[cfg(windows)]
pub mod window;

/// The master SVG, compiled in so the exe has no loose asset files.
pub const PEBBLE_SVG: &[u8] = include_bytes!("../../../../data/brand/pebble.svg");
