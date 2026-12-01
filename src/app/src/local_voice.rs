//! Speech to text on this PC (#84): whisper.cpp in `%APPDATA%\Teko\voice`, downloaded on demand
//! through Brook's engine with pinned SHA-256 hashes (`teko_core::local_voice`). Voice ask,
//! dictation and voice command use it when Settings > Voice says so, or when Gemini is busy or
//! out of quota and it is installed.

use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use serde::Serialize;
use tauri::{AppHandle, Emitter};
use teko_core::local_voice as lv;
use teko_core::settings;

use crate::log;

fn dir() -> PathBuf {
    settings::default_path().with_file_name("voice")
}

fn cli() -> PathBuf {
    dir().join(lv::CLI)
}

fn model() -> PathBuf {
    dir().join(lv::MODEL_FILE)
}

/// Both files are in place (the model at its exact size, so a cut download never counts).
pub fn ready() -> bool {
    cli().is_file()
        && std::fs::metadata(model()).is_ok_and(|m| m.len() == lv::MODEL_BYTES)
}

static INSTALLING: AtomicBool = AtomicBool::new(false);

#[derive(Clone, Serialize)]
struct Progress {
    done: u64,
    total: u64,
}

#[derive(Serialize)]
pub struct LocalVoice {
    ready: bool,
    installing: bool,
    /// Download size in MB, for the button.
    size_mb: u64,
}

#[tauri::command]
pub fn local_voice_state() -> LocalVoice {
    LocalVoice {
        ready: ready(),
        installing: INSTALLING.load(Ordering::SeqCst),
        size_mb: (lv::ENGINE_BYTES + lv::MODEL_BYTES).div_ceil(1_000_000),
    }
}

/// Downloads and checks both files, then unpacks the engine. Progress goes out as
/// `voice://local_progress`; the result is Ok or a short plain reason.
#[tauri::command]
pub async fn local_voice_install(app: AppHandle) -> Result<(), String> {
    if INSTALLING.swap(true, Ordering::SeqCst) {
        return Err("busy".into());
    }
    let r = install(&app).await;
    INSTALLING.store(false, Ordering::SeqCst);
    if let Err(e) = &r {
        log(&format!("local voice install failed: {e}"));
    }
    r
}

/// Removes the engine and model (about 80 MB).
#[tauri::command]
pub fn local_voice_remove() -> Result<(), String> {
    if INSTALLING.load(Ordering::SeqCst) {
        return Err("busy".into());
    }
    match std::fs::remove_dir_all(dir()) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e.to_string()),
    }
}

async fn install(app: &AppHandle) -> Result<(), String> {
    let staging = dir().join("download");
    std::fs::create_dir_all(&staging).map_err(|e| e.to_string())?;
    let total = lv::ENGINE_BYTES + lv::MODEL_BYTES;
    let zip = crate::brook::fetch_checked(lv::ENGINE_URL, lv::ENGINE_SHA256, &staging, |d| {
        let _ = app.emit("voice://local_progress", Progress { done: d, total });
    })
    .await?;
    let bin = crate::brook::fetch_checked(lv::MODEL_URL, lv::MODEL_SHA256, &staging, |d| {
        let _ = app.emit(
            "voice://local_progress",
            Progress {
                done: lv::ENGINE_BYTES + d,
                total,
            },
        );
    })
    .await?;
    // Windows' own tar unpacks zip files: no extra dependency.
    let unpack = Command::new("tar")
        .arg("-xf")
        .arg(&zip)
        .arg("-C")
        .arg(dir())
        .creation_flags(CREATE_NO_WINDOW)
        .status()
        .map_err(|e| e.to_string())?;
    if !unpack.success() || !cli().is_file() {
        return Err("unpack".into());
    }
    std::fs::rename(&bin, model()).map_err(|e| e.to_string())?;
    let _ = std::fs::remove_dir_all(&staging);
    Ok(())
}

use std::os::windows::process::CommandExt as _;
const CREATE_NO_WINDOW: u32 = 0x0800_0000; // a GUI app must not flash a console

/// Longest a transcription may take before it is given up (a minute of speech on a slow CPU).
const LIMIT: Duration = Duration::from_secs(90);

/// The words in a 16 kHz WAV recording, or a short reason. Blocking: call it off the async
/// threads (`spawn_blocking`).
pub fn transcribe(wav: &[u8], ui_lang: &str) -> Result<String, String> {
    if !ready() {
        return Err("not_installed".into());
    }
    let file = std::env::temp_dir().join(format!("teko-voice-{}.wav", std::process::id()));
    std::fs::write(&file, wav).map_err(|e| e.to_string())?;
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get() / 2);
    let mut child = Command::new(cli())
        .args(lv::args(
            &model().to_string_lossy(),
            &file.to_string_lossy(),
            lv::language(ui_lang),
            threads,
        ))
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map_err(|e| e.to_string())?;
    let started = std::time::Instant::now();
    let status = loop {
        if let Some(s) = child.try_wait().map_err(|e| e.to_string())? {
            break s;
        }
        if started.elapsed() > LIMIT {
            let _ = child.kill();
            let _ = std::fs::remove_file(&file);
            return Err("timeout".into());
        }
        std::thread::sleep(Duration::from_millis(30));
    };
    let mut out = String::new();
    if let Some(mut so) = child.stdout.take() {
        use std::io::Read as _;
        let _ = so.read_to_string(&mut out);
    }
    let _ = std::fs::remove_file(&file);
    if !status.success() {
        return Err(format!("engine exit {status}"));
    }
    log(&format!(
        "local voice: {} ms",
        started.elapsed().as_millis()
    ));
    Ok(lv::words(&out))
}
