//! Windows that are only hidden after use (chat, Finder, Brook...) are destroyed once they have
//! stayed hidden a while, so the WebView2 engine (about 300 MB with its helper processes) can
//! stop when nothing is on screen. The next use builds the window again, as the first use does,
//! and its page reads its state back from Rust.

use std::collections::HashMap;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Manager};

/// Not here: the Ask bubble (it must open at once, and Ask writes into it while hidden), the
/// drop ring (built ahead so a drag finds it ready) and the guide overlay (it hides mid-run).
const LABELS: [&str; 6] = ["agent", "along", "brook", "chat", "sheet", "finder"];
/// How long a window stays hidden before it goes.
const AFTER: Duration = Duration::from_secs(10 * 60);
const EVERY: Duration = Duration::from_secs(30);

pub fn start(app: &AppHandle) {
    let app = app.clone();
    std::thread::spawn(move || {
        let mut hidden: HashMap<&str, Instant> = HashMap::new();
        loop {
            std::thread::sleep(EVERY);
            for label in LABELS {
                let w = app
                    .get_webview_window(label)
                    .filter(|w| !w.is_visible().unwrap_or(true));
                let Some(w) = w else {
                    hidden.remove(label);
                    continue;
                };
                if due(
                    hidden.entry(label).or_insert_with(Instant::now),
                    Instant::now(),
                ) {
                    hidden.remove(label);
                    let _ = w.destroy();
                }
            }
        }
    });
}

/// Hidden since `since`: is it time to let it go?
fn due(since: &Instant, now: Instant) -> bool {
    now.saturating_duration_since(*since) >= AFTER
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_window_goes_only_after_staying_hidden_long_enough() {
        let t = Instant::now();
        assert!(!due(&t, t));
        assert!(!due(&t, t + AFTER - Duration::from_secs(1)));
        assert!(due(&t, t + AFTER));
        assert!(
            !LABELS.contains(&"bubble") && !LABELS.contains(&"guide") && !LABELS.contains(&"drop")
        );
    }
}
