//! Plays a 16 kHz mono WAV as if it were being recorded and runs the card's live transcript on
//! it (one request at a time on the audio so far, as `agent.rs` does), printing when words
//! arrive, then the plan from the whole recording. Uses the key saved in Teko.
//! cargo run -p teko --example live -- path\to\speech.wav

use std::time::{Duration, Instant};
use teko_ai::{agent, CancellationToken, Provider, ProviderConfig};
use teko_core::command;

fn main() {
    tauri::async_runtime::block_on(run());
}

async fn run() {
    let path = std::env::args().nth(1).expect("a 16 kHz mono WAV");
    let wav = std::fs::read(path).expect("read the WAV");
    let data = wav
        .windows(4)
        .position(|w| w == b"data")
        .expect("data chunk")
        + 8;
    let samples: Vec<i16> = wav[data..]
        .as_chunks::<2>()
        .0
        .iter()
        .map(|b| i16::from_le_bytes(*b))
        .collect();
    let key = teko_win::keys::get(teko_win::keys::SERVICE, "gemini")
        .ok()
        .flatten()
        .expect("no Gemini key saved in Teko");
    let cfg = ProviderConfig::new(Provider::Gemini, Some(key));
    let total = samples.len() / 16;
    let t0 = Instant::now();
    let token = CancellationToken::new();
    let mut sent = 0;
    loop {
        let now = (t0.elapsed().as_millis() as usize).min(total);
        if now >= total {
            break;
        }
        if now - sent < teko_core::endpoint::LIVE_EVERY_MS as usize {
            tokio::time::sleep(Duration::from_millis(20)).await;
            continue;
        }
        sent = now;
        let part = teko_win::audio::wav(&samples[..now * 16], 16_000);
        let words = agent::words(&cfg, &part, &token, |_| {}).await;
        println!(
            "{:>6} ms  (audio to {now} ms)  {}",
            t0.elapsed().as_millis(),
            words.unwrap_or_else(|e| format!("error {e:?}"))
        );
    }
    let t = Instant::now();
    let calls = agent::plan(
        &cfg,
        command::SYSTEM,
        &command::declarations(),
        agent::Input::Audio(&teko_win::audio::wav(&samples, 16_000), ""),
        &token,
    )
    .await
    .expect("planning");
    let heard = calls
        .iter()
        .find(|c| c.name == "heard")
        .and_then(|c| c.args["text"].as_str())
        .unwrap_or("");
    let names: Vec<&str> = calls.iter().map(|c| c.name.as_str()).collect();
    println!(
        "speech {total} ms; audio plan {} ms after: {names:?} heard: {heard}",
        t.elapsed().as_millis()
    );
}
