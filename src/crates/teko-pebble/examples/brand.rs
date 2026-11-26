//! Writes the master mood SVGs to the folder given as the first argument (knowledge/brand).
//! Run: cargo run -p teko-pebble --example brand -- ../knowledge/brand

use teko_pebble::mood::mood_svg;
use teko_pebble::{Mascot, Mood};

fn main() {
    let dir = std::env::args().nth(1).expect("folder to write into");
    std::fs::create_dir_all(&dir).expect("create folder");
    for (name, mood) in [
        ("idle", Mood::Idle),
        ("listening", Mood::Listening),
        ("thinking", Mood::Thinking),
        ("happy", Mood::Happy),
        ("oops", Mood::Oops),
        ("sleeping", Mood::Sleeping),
    ] {
        let svg = mood_svg(Mascot::Pebble, mood, (0, 0), false);
        std::fs::write(format!("{dir}/pebble-{name}.svg"), svg).expect("write svg");
    }
}
