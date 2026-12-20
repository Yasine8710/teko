//! Local Ollama housekeeping: start it when it is not running (#261), unload the models Teko
//! loaded when Teko quits (#262), and download a missing model (#263).

use std::path::PathBuf;
use std::process::Child;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use reqwest::{Client, RequestBuilder, Response};
use serde_json::{json, Value};

use crate::{guard, ok_or_error, wire, AiError, CancellationToken, Provider, ProviderConfig};

/// Cold start measured 12.9 s in Orbit; 30 s leaves room for a slow disk.
const START_WAIT: Duration = Duration::from_secs(30);
const PING_WAIT: Duration = Duration::from_millis(1500);
pub const DOWNLOAD_URL: &str = "https://ollama.com/download";

/// The `ollama serve` Teko started itself; only this one is stopped on quit.
static CHILD: Mutex<Option<Child>> = Mutex::new(None);
/// (server, model) pairs Teko sent a request to; only these are unloaded on quit.
static USED: Mutex<Vec<(String, String)>> = Mutex::new(Vec::new());
/// One start at a time: two requests at once must not launch two servers.
static STARTING: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// Teko starts only the default Ollama on this PC (port 11434); a server on another address or
/// port is someone's own setup.
pub(crate) fn is_local(base: &str) -> bool {
    let rest = base.split("://").nth(1).unwrap_or(base);
    let rest = rest.split('/').next().unwrap_or("");
    let (host, port) = match rest.strip_prefix("[::1]") {
        Some(p) => ("[::1]", p.strip_prefix(':')),
        None => match rest.rsplit_once(':') {
            Some((h, p)) => (h, Some(p)),
            None => (rest, None),
        },
    };
    matches!(host, "localhost" | "127.0.0.1" | "[::1]") && port == Some("11434")
}

/// Ollama answers on `base`.
async fn alive(client: &Client, base: &str) -> bool {
    let never = CancellationToken::new();
    let rb = client.get(format!("{base}/api/version")).timeout(PING_WAIT);
    matches!(guard(&never, PING_WAIT, rb.send()).await, Ok(r) if r.status().is_success())
}

/// Where `ollama.exe` is: on PATH, else the per-user install folder.
fn find_exe() -> Option<PathBuf> {
    let name = if cfg!(windows) {
        "ollama.exe"
    } else {
        "ollama"
    };
    let on_path = std::env::var_os("PATH")
        .into_iter()
        .flat_map(|p| std::env::split_paths(&p).collect::<Vec<_>>())
        .map(|d| d.join(name));
    let installed = std::env::var_os("LOCALAPPDATA")
        .map(|d| PathBuf::from(d).join("Programs").join("Ollama").join(name));
    on_path.chain(installed).find(|p| p.is_file())
}

fn spawn(exe: &PathBuf) -> std::io::Result<Child> {
    let mut cmd = std::process::Command::new(exe);
    cmd.arg("serve")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd.spawn()
}

fn not_installed() -> AiError {
    AiError::Other(format!(
        "Ollama is not installed on this PC. Get it from {DOWNLOAD_URL}"
    ))
}

/// Sends `rb`. When a local Ollama does not answer, starts it and sends once more (#261).
pub(crate) async fn send(
    cfg: &ProviderConfig,
    rb: RequestBuilder,
    cancel: &CancellationToken,
    idle: Duration,
) -> Result<Response, AiError> {
    let again = (cfg.provider == Provider::Ollama && is_local(&wire::base(cfg)))
        .then(|| rb.try_clone())
        .flatten();
    match (guard(cancel, idle, rb.send()).await, again) {
        (Err(AiError::Offline), Some(again)) => {
            ready(crate::client()?, cfg).await?;
            guard(cancel, idle, again.send()).await
        }
        (r, _) => r,
    }
}

/// Starts the local `ollama serve` when it does not answer and waits until it does.
/// A server that answers (it was only slow) is left alone and the request's error stands.
pub(crate) async fn ready(client: &Client, cfg: &ProviderConfig) -> Result<(), AiError> {
    let base = wire::base(cfg);
    if !is_local(&base) || alive(client, &base).await {
        return Err(AiError::Offline);
    }
    let _one = STARTING.lock().await;
    if alive(client, &base).await {
        return Ok(()); // another request started it meanwhile
    }
    let exe = find_exe().ok_or_else(not_installed)?;
    let child = spawn(&exe).map_err(|e| AiError::Other(format!("Ollama did not start: {e}")))?;
    if let Ok(mut c) = CHILD.lock() {
        if let Some(mut old) = c.replace(child) {
            let _ = old.kill(); // an earlier child that died or never answered
        }
    }
    let t0 = Instant::now();
    while t0.elapsed() < START_WAIT {
        tokio::time::sleep(Duration::from_millis(300)).await;
        if alive(client, &base).await {
            return Ok(());
        }
        let ended = CHILD
            .lock()
            .ok()
            .and_then(|mut c| c.as_mut()?.try_wait().ok().flatten());
        if ended.is_some() {
            return Err(AiError::Other(
                "Ollama stopped right after it started".into(),
            ));
        }
    }
    Err(AiError::Offline)
}

/// Remembers that Teko loaded `cfg.model` on its Ollama server.
pub(crate) fn note_used(cfg: &ProviderConfig) {
    if cfg.provider != Provider::Ollama || cfg.model.trim().is_empty() {
        return;
    }
    let pair = (wire::base(cfg), cfg.model.trim().to_string());
    if let Ok(mut u) = USED.lock() {
        if !u.contains(&pair) {
            u.push(pair);
        }
    }
}

/// On quit: unload every model Teko used (`keep_alive: 0`), then stop the server Teko started.
/// Models other apps loaded and a server Teko did not start are left alone.
pub async fn on_quit() {
    let used = USED
        .lock()
        .map(|mut u| std::mem::take(&mut *u))
        .unwrap_or_default();
    if let Ok(client) = crate::client() {
        for (base, model) in used {
            let never = CancellationToken::new();
            let rb = client
                .post(format!("{base}/api/generate"))
                .timeout(PING_WAIT)
                .body(unload_body(&model).to_string());
            let _ = guard(&never, PING_WAIT, rb.send()).await;
        }
    }
    if let Ok(mut c) = CHILD.lock() {
        if let Some(mut child) = c.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

pub(crate) fn unload_body(model: &str) -> Value {
    json!({ "model": model, "keep_alive": 0 })
}

/// `model` is in the server's list (`llama3.2` matches `llama3.2:latest`).
pub fn has_model(listed: &[String], model: &str) -> bool {
    let m = model.trim();
    let full = if m.contains(':') {
        m.to_string()
    } else {
        format!("{m}:latest")
    };
    listed.iter().any(|l| l == m || *l == full)
}

/// Downloads `model` into Ollama (`/api/pull`). `on_progress` gets 0-100 while layers arrive.
pub async fn pull(
    cfg: &ProviderConfig,
    model: &str,
    cancel: &CancellationToken,
    mut on_progress: impl FnMut(u8),
) -> Result<(), AiError> {
    let client = crate::client()?;
    // A pull can pause minutes between lines while a big layer is checked.
    let idle = Duration::from_secs(300);
    let rb = client
        .post(format!("{}/api/pull", wire::base(cfg)))
        .body(json!({ "model": model.trim(), "stream": true }).to_string());
    let mut resp = ok_or_error(send(cfg, rb, cancel, idle).await?, cancel, idle).await?;
    let mut buf: Vec<u8> = Vec::new();
    while let Some(c) = guard(cancel, idle, resp.chunk()).await? {
        buf.extend_from_slice(&c);
        while let Some(i) = buf.iter().position(|&b| b == b'\n') {
            let line: Vec<u8> = buf.drain(..=i).collect();
            match pull_line(&String::from_utf8_lossy(&line))? {
                PullStep::Percent(p) => on_progress(p),
                PullStep::Done => return Ok(()),
                PullStep::Other => {}
            }
        }
    }
    Err(AiError::Offline)
}

#[derive(Debug, PartialEq)]
pub(crate) enum PullStep {
    Percent(u8),
    Done,
    Other,
}

pub(crate) fn pull_line(line: &str) -> Result<PullStep, AiError> {
    let Ok(v) = serde_json::from_str::<Value>(line.trim()) else {
        return Ok(PullStep::Other);
    };
    if let Some(e) = v["error"].as_str() {
        return Err(AiError::Other(e.to_string()));
    }
    if v["status"] == "success" {
        return Ok(PullStep::Done);
    }
    match (v["completed"].as_u64(), v["total"].as_u64()) {
        (Some(c), Some(t)) if t > 0 => Ok(PullStep::Percent((c.min(t) * 100 / t) as u8)),
        _ => Ok(PullStep::Other),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_default_server_on_this_pc_is_started() {
        assert!(is_local("http://localhost:11434"));
        assert!(is_local("http://127.0.0.1:11434/"));
        assert!(is_local("http://[::1]:11434"));
        assert!(!is_local("http://localhost"));
        assert!(!is_local("http://127.0.0.1:1"));
        assert!(!is_local("http://192.168.1.5:11434"));
        assert!(!is_local("https://ollama.example.com"));
        assert!(!is_local("http://localhost.evil.com"));
    }

    #[test]
    fn model_names_match_with_or_without_tag() {
        let listed = vec!["llama3.2:latest".to_string(), "qwen3:8b".to_string()];
        assert!(has_model(&listed, "llama3.2"));
        assert!(has_model(&listed, "llama3.2:latest"));
        assert!(has_model(&listed, "qwen3:8b"));
        assert!(!has_model(&listed, "qwen3"));
        assert!(!has_model(&listed, "mistral"));
    }

    #[test]
    fn pull_lines_give_percent_done_or_error() {
        assert_eq!(
            pull_line(r#"{"status":"pulling manifest"}"#).unwrap(),
            PullStep::Other
        );
        assert_eq!(
            pull_line(r#"{"status":"pulling a1","total":200,"completed":50}"#).unwrap(),
            PullStep::Percent(25)
        );
        assert_eq!(
            pull_line(r#"{"status":"success"}"#).unwrap(),
            PullStep::Done
        );
        assert!(pull_line(r#"{"error":"pull model manifest: file does not exist"}"#).is_err());
        assert_eq!(pull_line("not json").unwrap(), PullStep::Other);
    }

    #[test]
    fn unload_sets_keep_alive_zero() {
        assert_eq!(
            unload_body("llama3.2"),
            json!({"model":"llama3.2","keep_alive":0})
        );
    }

    #[test]
    fn other_providers_are_never_noted() {
        let g = ProviderConfig::new(Provider::Gemini, Some("k".into()));
        note_used(&g);
        assert!(USED.lock().unwrap().iter().all(|(_, m)| m != &g.model));
    }
}
