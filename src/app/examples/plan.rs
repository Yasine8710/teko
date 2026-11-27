//! Sends one typed request to Gemini the way a voice command is planned and prints the checked
//! plan (step names, file sizes, time). Uses the key saved in Teko. Run by hand:
//! cargo run -p teko --example plan -- "create a folder called calculator, ..."

use std::time::Instant;
use teko_ai::{agent, CancellationToken, Provider, ProviderConfig};
use teko_core::command::{self, Call, Plan, Step};

fn main() {
    tauri::async_runtime::block_on(run());
}

async fn run() {
    let ask = std::env::args().nth(1).expect("say what to do in quotes");
    let key = teko_win::keys::get(teko_win::keys::SERVICE, "gemini")
        .ok()
        .flatten()
        .expect("no Gemini key saved in Teko");
    let cfg = ProviderConfig::new(Provider::Gemini, Some(key));
    let t = Instant::now();
    let calls = agent::plan(
        &cfg,
        command::SYSTEM,
        &command::declarations(),
        agent::Input::Text(&ask),
        &CancellationToken::new(),
    )
    .await
    .expect("planning");
    println!(
        "{} calls in {:.1} s ({})",
        calls.len(),
        t.elapsed().as_secs_f32(),
        cfg.model
    );
    let calls: Vec<Call> = calls
        .into_iter()
        .map(|c| Call {
            name: c.name,
            args: c.args,
        })
        .collect();
    match Plan::from_calls(&calls) {
        Ok(p) => {
            for s in &p.steps {
                match s {
                    Step::WriteFile { name, content } => {
                        println!("- Write {name} ({} chars)", content.len())
                    }
                    s => println!("- {}", s.describe()),
                }
            }
        }
        Err(e) => println!("rejected: {e:?}"),
    }
}
