//! Voice commands, AI side: one request that turns what the person said (audio, or text) into
//! function calls. Only the shape of the exchange lives here; what the functions are, and
//! whether a call is allowed, is decided by the caller (`teko_core::command`).
//!
//! Measured on 2026-11-25 with Gemini's light model: text to plan takes 0.5 to 0.7 s; audio to
//! plan about 1 s when the service is quiet and 2 to 5 s when it is busy.

use std::time::Duration;

use base64::Engine as _;
use serde_json::{json, Value};

use crate::{
    client, fallback_models, guard, ok_or_error, wire, AiError, CancellationToken, Provider,
    ProviderConfig,
};

/// A plan can carry whole files (a small website), and the answer only starts once it is all
/// written: wait well past a chat's first byte, not forever.
pub const PLAN_TIMEOUT: Duration = Duration::from_secs(90);

#[derive(Clone, Debug, PartialEq)]
pub struct FunctionCall {
    pub name: String,
    pub args: Value,
}

pub enum Input<'a> {
    Text(&'a str),
    /// A WAV recording of the person speaking, and what Teko knows around it (the window in
    /// front, the apps on this PC), which helps the AI hear names right. May be empty.
    Audio(&'a [u8], &'a str),
}

/// What the AI is asked to do with the audio, which an earlier trial showed it must be told
/// plainly: without it, a two-part request came back as one call.
const AUDIO_NOTE: &str = "The audio is what the person said. Work out EVERY separate thing they asked for and make one function call for each, in order. A request with two parts needs two calls.";

pub async fn plan(
    cfg: &ProviderConfig,
    system: &str,
    tools: &Value,
    input: Input<'_>,
    cancel: &CancellationToken,
) -> Result<Vec<FunctionCall>, AiError> {
    plan_with(client()?, cfg, system, tools, input, cancel, PLAN_TIMEOUT).await
}

fn parts(input: &Input<'_>) -> Value {
    match input {
        Input::Text(t) => json!([{"text": t}]),
        Input::Audio(wav, context) => json!([
            {"inlineData": {"mimeType": "audio/wav", "data": base64::engine::general_purpose::STANDARD.encode(wav)}},
            {"text": if context.is_empty() { AUDIO_NOTE.to_string() } else { format!("{AUDIO_NOTE}

{context}") }}
        ]),
    }
}

/// What the live transcript is asked for: the words only, so a cut-off recording still reads.
const WORDS: &str = "Write down exactly what the person has said so far, in the language they speak, as plain text with no punctuation fixes or comments. The recording may stop mid-word: leave that word out. If there is no speech, output nothing.";

/// The words in a recording that is still going on, for the card while the person speaks.
/// `on_text` gets the transcript so far as it streams in. Planning does not depend on it.
pub async fn words(
    cfg: &ProviderConfig,
    wav: &[u8],
    cancel: &CancellationToken,
    mut on_text: impl FnMut(&str) + Send,
) -> Result<String, AiError> {
    let req = crate::ChatRequest {
        system: Some(WORDS.into()),
        messages: vec![crate::Message {
            role: crate::Role::User,
            content: vec![crate::Part::Audio {
                mime: "audio/wav".into(),
                data_b64: base64::engine::general_purpose::STANDARD.encode(wav),
            }],
        }],
    };
    let mut acc = String::new();
    let a = crate::stream_resilient(cfg, &req, cancel, |d: &str| {
        acc.push_str(d);
        on_text(acc.trim());
    })
    .await?;
    Ok(a.text.trim().to_string())
}

pub(crate) async fn plan_with(
    client: &reqwest::Client,
    cfg: &ProviderConfig,
    system: &str,
    tools: &Value,
    input: Input<'_>,
    cancel: &CancellationToken,
    idle: Duration,
) -> Result<Vec<FunctionCall>, AiError> {
    if cancel.is_cancelled() {
        return Err(AiError::Cancelled);
    }
    if cfg.provider != Provider::Gemini {
        return Err(AiError::Other(format!(
            "Voice commands need Gemini; {} can't take them yet.",
            cfg.provider.name()
        )));
    }
    let key = wire::key(cfg)?;
    let base = wire::base(cfg);
    let make = |thinking: bool| {
        let mut gen = json!({"temperature": 0});
        if thinking {
            gen["thinkingConfig"] = json!({"thinkingLevel": "minimal"});
        }
        json!({
            "systemInstruction": {"parts": [{"text": system}]},
            "contents": [{"role": "user", "parts": parts(&input)}],
            "tools": tools,
            "toolConfig": {"functionCallingConfig": {"mode": "ANY"}},
            "generationConfig": gen,
        })
        .to_string()
    };
    let body = make(true);
    let plain = make(false);
    let mut models = vec![cfg.model.clone()];
    models.extend(
        fallback_models(Provider::Gemini, &cfg.model)
            .into_iter()
            .map(String::from),
    );
    let mut last = AiError::Busy;
    for model in models {
        let mut sent = &body;
        let resp = loop {
            let rb = client
                .post(format!("{base}/v1beta/models/{model}:generateContent"))
                .header("x-goog-api-key", key)
                .header("content-type", "application/json")
                .body(sent.clone());
            let resp = guard(cancel, idle, rb.send()).await?;
            match ok_or_error(resp, cancel, idle).await {
                Ok(r) => break Some(r),
                // This model is busy or out of quota: the next one has its own.
                Err(e @ (AiError::Busy | AiError::Quota)) => {
                    last = e;
                    break None;
                }
                // Some models refuse the thinking level: ask again without it.
                Err(AiError::Other(m))
                    if m.contains("hinking level") && !std::ptr::eq(sent, &plain) =>
                {
                    sent = &plain;
                }
                Err(e) => return Err(e),
            }
        };
        let Some(resp) = resp else { continue };
        let text = guard(cancel, idle, resp.text()).await?;
        let v: Value = serde_json::from_str(&text)
            .map_err(|_| AiError::Other("the AI's answer was not readable".into()))?;
        return Ok(v["candidates"][0]["content"]["parts"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|p| {
                let f = p.get("functionCall")?;
                Some(FunctionCall {
                    name: f["name"].as_str()?.to_string(),
                    args: f.get("args").cloned().unwrap_or(Value::Null),
                })
            })
            .collect());
    }
    Err(last)
}
