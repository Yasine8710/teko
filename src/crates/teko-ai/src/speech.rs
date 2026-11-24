//! Text to speech with the person's AI provider. One call returns one WAV clip for one piece of
//! text. Only Gemini and OpenAI have voices; the caller falls back to Windows voices for the rest.
//!
//! Request shapes are from the providers' current docs (read 2026-11-24): Gemini's Interactions
//! API (`/v1beta/interactions`) for the 3.x speech models and `generateContent` for the older
//! 2.5 one; OpenAI's `/v1/audio/speech`, which OpenAI says shuts down on 2027-01-06.

use std::time::Duration;

use base64::Engine as _;
use reqwest::Client;
use serde_json::{json, Value};

use crate::{
    client, guard, ok_or_error, wire, AiError, CancellationToken, Provider, ProviderConfig,
};

/// A clip takes seconds to make (Gemini: about 3 s plus a little per character).
pub const SPEECH_TIMEOUT: Duration = Duration::from_secs(45);

pub const GEMINI_VOICES: [&str; 30] = [
    "Zephyr",
    "Puck",
    "Charon",
    "Kore",
    "Fenrir",
    "Leda",
    "Orus",
    "Aoede",
    "Callirrhoe",
    "Autonoe",
    "Enceladus",
    "Iapetus",
    "Umbriel",
    "Algieba",
    "Despina",
    "Erinome",
    "Algenib",
    "Rasalgethi",
    "Laomedeia",
    "Achernar",
    "Alnilam",
    "Schedar",
    "Gacrux",
    "Pulcherrima",
    "Achird",
    "Zubenelgenubi",
    "Vindemiatrix",
    "Sadachbia",
    "Sadaltager",
    "Sulafat",
];
pub const OPENAI_VOICES: [&str; 13] = [
    "marin", "cedar", "alloy", "ash", "ballad", "coral", "echo", "fable", "nova", "onyx", "sage",
    "shimmer", "verse",
];

/// Newest first. A model the key cannot use (not found) falls through to the next one.
const GEMINI_MODELS: [&str; 3] = [
    "gemini-3.8-flash-tts",
    "gemini-3.1-flash-tts-preview",
    "gemini-2.5-flash-preview-tts",
];
const OPENAI_MODELS: [&str; 2] = ["gpt-4o-mini-tts", "tts-1"];

/// Does this provider offer a voice?
pub fn has_voice(p: Provider) -> bool {
    matches!(p, Provider::Gemini | Provider::OpenAI)
}

pub fn voices(p: Provider) -> &'static [&'static str] {
    match p {
        Provider::Gemini => &GEMINI_VOICES,
        Provider::OpenAI => &OPENAI_VOICES,
        _ => &[],
    }
}

/// `wanted` when the provider has it, else the provider's default (an old Windows voice name or a
/// voice of another provider must not reach the request).
pub fn resolve_voice(p: Provider, wanted: &str) -> &'static str {
    let list = voices(p);
    let default = match p {
        Provider::Gemini => "Kore",
        _ => "marin",
    };
    list.iter()
        .find(|v| v.eq_ignore_ascii_case(wanted.trim()))
        .copied()
        .unwrap_or(if list.is_empty() { "" } else { default })
}

/// WAV bytes for `text`, spoken by the provider's `voice`.
pub async fn synthesize(
    cfg: &ProviderConfig,
    text: &str,
    voice: &str,
    cancel: &CancellationToken,
) -> Result<Vec<u8>, AiError> {
    synthesize_with(client()?, cfg, text, voice, cancel, SPEECH_TIMEOUT).await
}

pub(crate) async fn synthesize_with(
    client: &Client,
    cfg: &ProviderConfig,
    text: &str,
    voice: &str,
    cancel: &CancellationToken,
    timeout: Duration,
) -> Result<Vec<u8>, AiError> {
    if cancel.is_cancelled() {
        return Err(AiError::Cancelled);
    }
    let voice = resolve_voice(cfg.provider, voice);
    let models: &[&str] = match cfg.provider {
        Provider::Gemini => &GEMINI_MODELS,
        Provider::OpenAI => &OPENAI_MODELS,
        _ => {
            return Err(AiError::Other(format!(
                "{} has no voice. Teko reads with a Windows voice.",
                cfg.provider.name()
            )))
        }
    };
    let key = wire::key(cfg)?;
    let base = wire::base(cfg);
    let mut last = AiError::Other("no voice model answered".into());
    for model in models {
        let rb = match cfg.provider {
            Provider::OpenAI => client
                .post(format!("{base}/v1/audio/speech"))
                .bearer_auth(key)
                .header("content-type", "application/json")
                .body(
                    json!({"model": model, "input": text, "voice": voice, "response_format": "wav"})
                        .to_string(),
                ),
            _ if model.contains("2.5") => client
                .post(format!("{base}/v1beta/models/{model}:generateContent"))
                .header("x-goog-api-key", key)
                .header("content-type", "application/json")
                .body(
                    json!({
                        "contents": [{"parts": [{"text": text}]}],
                        "generationConfig": {
                            "responseModalities": ["AUDIO"],
                            "speechConfig": {"voiceConfig": {"prebuiltVoiceConfig": {"voiceName": voice}}},
                        },
                    })
                    .to_string(),
                ),
            _ => client
                .post(format!("{base}/v1beta/interactions"))
                .header("x-goog-api-key", key)
                .header("content-type", "application/json")
                .body(
                    json!({
                        "model": model,
                        "input": [{"type": "user_input", "content": [{"type": "text", "text": text}]}],
                        "response_format": {"type": "audio"},
                        "generation_config": {"speech_config": [{"voice": voice}]},
                    })
                    .to_string(),
                ),
        };
        let resp = guard(cancel, timeout, rb.send()).await?;
        let resp = match ok_or_error(resp, cancel, timeout).await {
            Ok(r) => r,
            // A model this key cannot use: try the next one. Anything else is the answer.
            Err(AiError::Other(m)) if m.contains("error 404") || m.contains("error 400") => {
                last = AiError::Other(m);
                continue;
            }
            Err(e) => return Err(e),
        };
        let bytes = guard(cancel, timeout, resp.bytes()).await?;
        let wav = match cfg.provider {
            Provider::OpenAI => bytes.to_vec(),
            _ => gemini_audio(&bytes)?,
        };
        if wav.len() <= 44 {
            return Err(AiError::Other("the voice returned no sound".into()));
        }
        return Ok(wav);
    }
    Err(last)
}

/// Gemini's lighter speech model first: measured 2026-11-24, it starts and finishes sooner and
/// is rate-limited less than the full one.
const GEMINI_STREAM_MODELS: [&str; 2] = ["gemini-3.8-flash-lite-tts", "gemini-3.8-flash-tts"];

/// Streams `text` as 16-bit mono PCM: `on_pcm(samples, sample_rate)` gets each piece as the
/// provider makes it, so playback can start about 2 s after the request (Gemini, measured)
/// instead of after the whole clip. Returns Ok once the provider says the audio is complete.
/// An error after some audio was delivered means the rest is missing: the caller decides.
pub async fn stream(
    cfg: &ProviderConfig,
    text: &str,
    voice: &str,
    cancel: &CancellationToken,
    on_pcm: impl FnMut(&[u8], u32),
) -> Result<(), AiError> {
    stream_with(client()?, cfg, text, voice, cancel, SPEECH_TIMEOUT, on_pcm).await
}

pub(crate) async fn stream_with(
    client: &Client,
    cfg: &ProviderConfig,
    text: &str,
    voice: &str,
    cancel: &CancellationToken,
    idle: Duration,
    mut on_pcm: impl FnMut(&[u8], u32),
) -> Result<(), AiError> {
    if cancel.is_cancelled() {
        return Err(AiError::Cancelled);
    }
    let voice = resolve_voice(cfg.provider, voice);
    let models: &[&str] = match cfg.provider {
        Provider::Gemini => &GEMINI_STREAM_MODELS,
        Provider::OpenAI => &OPENAI_MODELS,
        _ => {
            return Err(AiError::Other(format!(
                "{} has no voice. Teko reads with a Windows voice.",
                cfg.provider.name()
            )))
        }
    };
    let key = wire::key(cfg)?;
    let base = wire::base(cfg);
    let mut last = AiError::Other("no voice model answered".into());
    for model in models {
        let rb = match cfg.provider {
            Provider::OpenAI => client
                .post(format!("{base}/v1/audio/speech"))
                .bearer_auth(key)
                .header("content-type", "application/json")
                .body(
                    json!({"model": model, "input": text, "voice": voice, "response_format": "pcm"})
                        .to_string(),
                ),
            _ => client
                .post(format!("{base}/v1beta/interactions"))
                .header("x-goog-api-key", key)
                .header("content-type", "application/json")
                .body(
                    json!({
                        "model": model,
                        "input": [{"type": "user_input", "content": [{"type": "text", "text": text}]}],
                        "response_format": {"type": "audio", "mime_type": "audio/l16", "sample_rate": 24000},
                        "generation_config": {"speech_config": [{"voice": voice}]},
                        "stream": true,
                    })
                    .to_string(),
                ),
        };
        let resp = guard(cancel, idle, rb.send()).await?;
        let mut resp = match ok_or_error(resp, cancel, idle).await {
            Ok(r) => r,
            // This model is out of quota or not available to this key: the next one may not be.
            Err(e @ AiError::Quota) => {
                last = e;
                continue;
            }
            Err(AiError::Other(m)) if m.contains("error 404") || m.contains("error 400") => {
                last = AiError::Other(m);
                continue;
            }
            Err(e) => return Err(e),
        };
        let mut delivered = false;
        let mut sse = String::new();
        let mut odd: Option<u8> = None; // a 16-bit sample cut in two by the network
        while let Some(chunk) = guard(cancel, idle, resp.chunk()).await? {
            let mut pcm: Vec<(Vec<u8>, u32)> = Vec::new();
            if cfg.provider == Provider::OpenAI {
                pcm.push((chunk.to_vec(), 24_000));
            } else {
                sse.push_str(&String::from_utf8_lossy(&chunk).replace("\r\n", "\n"));
                while let Some(i) = sse.find("\n\n") {
                    let event: String = sse.drain(..i + 2).collect();
                    if let Some(piece) = sse_audio(&event) {
                        pcm.push(piece);
                    }
                }
            }
            for (mut bytes, rate) in pcm {
                if let Some(b) = odd.take() {
                    bytes.insert(0, b);
                }
                if bytes.len() % 2 == 1 {
                    odd = bytes.pop();
                }
                if !bytes.is_empty() {
                    delivered = true;
                    on_pcm(&bytes, rate);
                }
            }
        }
        if delivered {
            return Ok(());
        }
        last = AiError::Other("the voice returned no sound".into());
    }
    Err(last)
}

/// The audio of one Gemini stream event (`step.delta` with base64 PCM), if it has any.
fn sse_audio(event: &str) -> Option<(Vec<u8>, u32)> {
    let json = event.lines().find_map(|l| l.strip_prefix("data:"))?.trim();
    let v: Value = serde_json::from_str(json).ok()?;
    let delta = v.get("delta")?;
    let data = delta.get("data")?.as_str()?;
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(data)
        .ok()?;
    let rate = delta["sample_rate"].as_u64().map_or(24_000, |r| r as u32);
    Some((bytes, rate))
}

/// The audio out of a Gemini reply, as WAV. Both API shapes put it in base64.
fn gemini_audio(body: &[u8]) -> Result<Vec<u8>, AiError> {
    let v: Value = serde_json::from_slice(body)
        .map_err(|_| AiError::Other("the voice reply was not readable".into()))?;
    let mut found: Option<(String, String)> = None; // (base64, mime)
                                                    // Interactions: steps[].content[] with type "audio".
    for step in v["steps"].as_array().into_iter().flatten() {
        for part in step["content"].as_array().into_iter().flatten() {
            if part["type"] == "audio" {
                if let Some(d) = part["data"].as_str() {
                    let mime = part["mime_type"].as_str().unwrap_or("audio/wav");
                    found = Some((d.to_string(), mime.to_string()));
                }
            }
        }
    }
    // generateContent: candidates[0].content.parts[].inlineData.
    if found.is_none() {
        for part in v["candidates"][0]["content"]["parts"]
            .as_array()
            .into_iter()
            .flatten()
        {
            if let Some(d) = part["inlineData"]["data"].as_str() {
                let mime = part["inlineData"]["mimeType"]
                    .as_str()
                    .unwrap_or("audio/l16");
                found = Some((d.to_string(), mime.to_string()));
            }
        }
    }
    let (data, mime) = found.ok_or_else(|| AiError::Other("the voice returned no sound".into()))?;
    let raw = base64::engine::general_purpose::STANDARD
        .decode(data.trim())
        .map_err(|_| AiError::Other("the voice audio was not readable".into()))?;
    if raw.starts_with(b"RIFF") {
        return Ok(raw);
    }
    // Headerless 16-bit PCM: the rate is in the mime type, 24 kHz when it is not.
    let rate = mime
        .split("rate=")
        .nth(1)
        .and_then(|r| r.split(|c: char| !c.is_ascii_digit()).next())
        .and_then(|r| r.parse().ok())
        .unwrap_or(24_000);
    Ok(pcm_to_wav(&raw, rate))
}

/// Wraps little-endian 16-bit mono PCM in a 44-byte WAV header.
pub fn pcm_to_wav(pcm: &[u8], rate: u32) -> Vec<u8> {
    let mut out = Vec::with_capacity(44 + pcm.len());
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + pcm.len() as u32).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes()); // PCM
    out.extend_from_slice(&1u16.to_le_bytes()); // mono
    out.extend_from_slice(&rate.to_le_bytes());
    out.extend_from_slice(&(rate * 2).to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&(pcm.len() as u32).to_le_bytes());
    out.extend_from_slice(pcm);
    out
}
