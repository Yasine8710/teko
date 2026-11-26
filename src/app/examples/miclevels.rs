//! Records 6 s from the default microphone and shows what the voice command's end-of-speech
//! detector makes of it. Run by hand while talking: cargo run -p teko --example miclevels

use std::sync::{Arc, Mutex};
use std::time::Duration;
use teko_core::endpoint::{Endpoint, Event};
use teko_win::audio::Recorder;

fn main() {
    let levels = Arc::new(Mutex::new(Vec::<f32>::new()));
    let l2 = levels.clone();
    let rec = Recorder::start(None, move |l| l2.lock().unwrap().push(l)).expect("microphone");
    std::thread::sleep(Duration::from_secs(6));
    let wav = rec.stop().expect("stop");
    let levels = levels.lock().unwrap();
    let max = levels.iter().cloned().fold(0f32, f32::max);
    let mut sorted = levels.clone();
    sorted.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let p = |q: f32| sorted[((sorted.len() - 1) as f32 * q) as usize];
    println!("wav bytes {}, levels {}", wav.len(), levels.len());
    println!(
        "min {:.4} p10 {:.4} median {:.4} p90 {:.4} max {:.4}",
        sorted[0],
        p(0.1),
        p(0.5),
        p(0.9),
        max
    );
    let mut e = Endpoint::new();
    let mut events = Vec::new();
    for (i, l) in levels.iter().enumerate() {
        let ev = e.push(*l);
        if ev != Event::Listening {
            events.push((i * 50, ev));
        }
    }
    println!(
        "threshold at end {:.4}; events (ms): {:?}",
        e.threshold(),
        events
    );
}
