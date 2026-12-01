//! Pebble, the Teko mascot: moods, rasterising, spring flight and its native window.
pub mod activity;
#[cfg(windows)]
pub mod drop;
pub mod fx;
pub mod mascot;
pub mod mood;
pub mod render;
pub mod spring;
#[cfg(windows)]
pub mod window;

pub use mascot::Mascot;
pub use mood::Mood;
#[cfg(windows)]
pub use window::PebbleWindow;

/// The master SVG, compiled in so the exe has no loose asset files.
pub const PEBBLE_SVG: &[u8] = include_bytes!("../../../../data/brand/pebble.svg");
