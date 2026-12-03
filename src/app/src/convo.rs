//! Conversation takeover, the running part. Plan:
//! knowledge/plans/2026-12-03-conversation-takeover.md. Pure rules live in `teko_core::convo`.

use crate::log;
use tauri::AppHandle;
use teko_core::convo::Heard;

/// Something the person did on their phone (a button, a typed answer). The takeover engine
/// (#114) acts on it; until a conversation waits for one, it is only noted.
pub fn heard(_app: &AppHandle, h: Heard) {
    let kind = match h {
        Heard::Start { .. } => "start",
        Heard::Button { .. } => "button",
        Heard::Words { .. } => "words",
    };
    log(&format!("convo: phone sent a {kind}, nothing waits for it"));
}
