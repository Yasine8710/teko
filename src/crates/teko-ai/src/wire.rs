//! Per-provider request bodies and stream event parsing.

use reqwest::{Client, RequestBuilder};
use serde_json::{json, Value};

use crate::{AiError, ChatRequest, Part, Provider, ProviderConfig, Role};

pub(crate) fn base(cfg: &ProviderConfig) -> String {
    let b = cfg
        .base_url
        .as_deref()
        .map(str::trim)
        .filter(|u| !u.is_empty())
        .unwrap_or(cfg.provider.default_base_url())
        .trim_end_matches('/');
    // Compatible servers are often given as ".../v1"; Teko adds /v1 itself.
    match cfg.provider {
        Provider::Compatible => b.strip_suffix("/v1").unwrap_or(b).to_string(),
        _ => b.to_string(),
    }
}

/// OpenAI needs its key; an OpenAI-compatible server often runs without one (#240).
pub(crate) fn openai_auth(
    rb: RequestBuilder,
    cfg: &ProviderConfig,
) -> Result<RequestBuilder, AiError> {
    match key(cfg) {
        Ok(k) => Ok(rb.bearer_auth(k)),
        Err(_) if cfg.provider == Provider::Compatible => Ok(rb),
        Err(e) => Err(e),
    }
}

pub(crate) fn key(cfg: &ProviderConfig) -> Result<&str, AiError> {
    match cfg.api_key.as_deref().map(str::trim) {
        Some(k) if !k.is_empty() => Ok(k),
        _ => Err(AiError::BadKey),
    }
}

fn no_document(who: &str) -> AiError {
    AiError::Other(format!(
        "{who} can't read PDF files. Use Gemini, Claude or OpenAI for PDFs."
    ))
}

fn no_audio(who: &str) -> AiError {
    AiError::Other(format!(
        "{who} can't listen to audio. Use Gemini for voice."
    ))
}

pub(crate) fn stream_request(
    client: &Client,
    cfg: &ProviderConfig,
    req: &ChatRequest,
) -> Result<RequestBuilder, AiError> {
    let b = base(cfg);
    let (rb, body) = match cfg.provider {
        Provider::Gemini => (
            client
                .post(format!(
                    "{b}/v1beta/models/{}:streamGenerateContent?alt=sse",
                    cfg.model
                ))
                .header("x-goog-api-key", key(cfg)?),
            gemini_body(cfg, req),
        ),
        Provider::Anthropic => (
            anthropic_headers(client.post(format!("{b}/v1/messages")), key(cfg)?),
            anthropic_body(cfg, req)?,
        ),
        Provider::OpenAI | Provider::Compatible => (
            openai_auth(client.post(format!("{b}/v1/chat/completions")), cfg)?,
            openai_body(cfg, req)?,
        ),
        Provider::Ollama => (client.post(format!("{b}/api/chat")), ollama_body(cfg, req)?),
    };
    Ok(rb
        .header("content-type", "application/json")
        .body(body.to_string()))
}

pub(crate) fn validate_request(
    client: &Client,
    cfg: &ProviderConfig,
) -> Result<RequestBuilder, AiError> {
    let b = base(cfg);
    Ok(match cfg.provider {
        Provider::Gemini => client
            .get(format!("{b}/v1beta/models/{}", cfg.model))
            .header("x-goog-api-key", key(cfg)?),
        Provider::Anthropic => {
            anthropic_headers(client.get(format!("{b}/v1/models?limit=1")), key(cfg)?)
        }
        Provider::OpenAI | Provider::Compatible => {
            openai_auth(client.get(format!("{b}/v1/models")), cfg)?
        }
        Provider::Ollama => client.get(format!("{b}/api/tags")),
    })
}

pub(crate) fn models_request(
    client: &Client,
    cfg: &ProviderConfig,
) -> Result<RequestBuilder, AiError> {
    let b = base(cfg);
    Ok(match cfg.provider {
        Provider::Gemini => client
            .get(format!("{b}/v1beta/models?pageSize=1000"))
            .header("x-goog-api-key", key(cfg)?),
        Provider::Anthropic => {
            anthropic_headers(client.get(format!("{b}/v1/models?limit=1000")), key(cfg)?)
        }
        Provider::OpenAI | Provider::Compatible => {
            openai_auth(client.get(format!("{b}/v1/models")), cfg)?
        }
        Provider::Ollama => client.get(format!("{b}/api/tags")),
    })
}

/// Model ids you can chat with, sorted. Gemini keeps only models that can generate content;
/// OpenAI drops the families that are not chat models (embeddings, speech, images, moderation).
pub(crate) fn parse_models(provider: Provider, v: &Value) -> Vec<String> {
    let names = |arr: &str, field: &str| -> Vec<String> {
        v[arr]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|m| m[field].as_str().map(str::to_string))
            .collect()
    };
    let mut out = match provider {
        Provider::Gemini => v["models"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|m| {
                m["supportedGenerationMethods"]
                    .as_array()
                    .is_some_and(|a| a.iter().any(|x| x == "generateContent"))
            })
            .filter_map(|m| m["name"].as_str())
            .map(|n| n.trim_start_matches("models/").to_string())
            .filter(|id| is_gemini_chat_model(id))
            .collect(),
        Provider::Anthropic => names("data", "id"),
        Provider::OpenAI | Provider::Compatible => names("data", "id")
            .into_iter()
            .filter(|id| {
                ![
                    "embedding",
                    "whisper",
                    "tts",
                    "dall-e",
                    "moderation",
                    "image",
                    "audio",
                    "realtime",
                    "transcribe",
                    "davinci",
                    "babbage",
                ]
                .iter()
                .any(|bad| id.contains(bad))
            })
            .collect(),
        Provider::Ollama => names("models", "name"),
    };
    out.sort();
    out.dedup();
    out
}

/// A Gemini model a person can hold a conversation with. The list also holds image, speech, live,
/// embedding and other research models; some answer a single question but fail a conversation
/// ("Multiturn chat is not enabled"), so only the `gemini-` chat families are offered.
pub(crate) fn is_gemini_chat_model(id: &str) -> bool {
    const NOT_CHAT: [&str; 13] = [
        "embedding",
        "image",
        "tts",
        "live",
        "audio",
        "robotics",
        "computer-use",
        "aqa",
        "imagen",
        "veo",
        "learnlm",
        "native",
        "dialog",
    ];
    id.starts_with("gemini-") && !NOT_CHAT.iter().any(|bad| id.contains(bad))
}

fn anthropic_headers(rb: RequestBuilder, key: &str) -> RequestBuilder {
    rb.header("x-api-key", key)
        .header("anthropic-version", "2023-06-01")
}

fn gemini_body(cfg: &ProviderConfig, req: &ChatRequest) -> Value {
    let contents: Vec<Value> = req
        .messages
        .iter()
        .map(|m| {
            let parts: Vec<Value> = m
                .content
                .iter()
                .map(|p| match p {
                    Part::Text(t) => json!({ "text": t }),
                    Part::Image { mime, data_b64 }
                    | Part::Audio { mime, data_b64 }
                    | Part::Document { mime, data_b64, .. } => {
                        json!({ "inline_data": { "mime_type": mime, "data": data_b64 } })
                    }
                })
                .collect();
            let role = if m.role == Role::User {
                "user"
            } else {
                "model"
            };
            json!({ "role": role, "parts": parts })
        })
        .collect();
    let mut body = json!({ "contents": contents });
    if let Some(s) = &req.system {
        body["system_instruction"] = json!({ "parts": [{ "text": s }] });
    }
    if let Some(level) = cfg.thinking {
        body["generationConfig"] = json!({ "thinkingConfig": { "thinkingLevel": level.as_str() } });
    }
    body
}

fn role_name(r: Role) -> &'static str {
    match r {
        Role::User => "user",
        Role::Assistant => "assistant",
    }
}

fn anthropic_body(cfg: &ProviderConfig, req: &ChatRequest) -> Result<Value, AiError> {
    let mut messages = Vec::new();
    for m in &req.messages {
        let mut content = Vec::new();
        for p in &m.content {
            content.push(match p {
                Part::Text(t) => json!({ "type": "text", "text": t }),
                Part::Image { mime, data_b64 } => json!({
                    "type": "image",
                    "source": { "type": "base64", "media_type": mime, "data": data_b64 }
                }),
                Part::Document { mime, data_b64, .. } => json!({
                    "type": "document",
                    "source": { "type": "base64", "media_type": mime, "data": data_b64 }
                }),
                Part::Audio { .. } => return Err(no_audio("Claude")),
            });
        }
        messages.push(json!({ "role": role_name(m.role), "content": content }));
    }
    // shortcut: fixed 4096 output tokens, enough for chat answers; make it a setting if users hit it.
    let mut body =
        json!({ "model": cfg.model, "max_tokens": 4096, "stream": true, "messages": messages });
    if let Some(s) = &req.system {
        body["system"] = json!(s);
    }
    Ok(body)
}

fn openai_body(cfg: &ProviderConfig, req: &ChatRequest) -> Result<Value, AiError> {
    let mut messages = Vec::new();
    if let Some(s) = &req.system {
        messages.push(json!({ "role": "system", "content": s }));
    }
    for m in &req.messages {
        let mut content = Vec::new();
        for p in &m.content {
            content.push(match p {
                Part::Text(t) => json!({ "type": "text", "text": t }),
                Part::Image { mime, data_b64 } => json!({
                    "type": "image_url",
                    "image_url": { "url": format!("data:{mime};base64,{data_b64}") }
                }),
                // Only OpenAI itself takes files; llama.cpp and LM Studio refuse them.
                Part::Document { .. } if cfg.provider == Provider::Compatible => {
                    return Err(no_document("This server"))
                }
                Part::Document {
                    mime,
                    name,
                    data_b64,
                } => json!({
                    "type": "file",
                    "file": { "filename": name, "file_data": format!("data:{mime};base64,{data_b64}") }
                }),
                Part::Audio { .. } => return Err(no_audio("This OpenAI model")),
            });
        }
        messages.push(json!({ "role": role_name(m.role), "content": content }));
    }
    Ok(json!({ "model": cfg.model, "stream": true, "messages": messages }))
}

fn ollama_body(cfg: &ProviderConfig, req: &ChatRequest) -> Result<Value, AiError> {
    let mut messages = Vec::new();
    if let Some(s) = &req.system {
        messages.push(json!({ "role": "system", "content": s }));
    }
    for m in &req.messages {
        let mut text = String::new();
        let mut images = Vec::new();
        for p in &m.content {
            match p {
                Part::Text(t) => text.push_str(t),
                Part::Image { data_b64, .. } => images.push(data_b64.as_str()),
                Part::Audio { .. } => return Err(no_audio("Ollama")),
                Part::Document { .. } => return Err(no_document("Ollama")),
            }
        }
        let mut msg = json!({ "role": role_name(m.role), "content": text });
        if !images.is_empty() {
            msg["images"] = json!(images);
        }
        messages.push(msg);
    }
    Ok(json!({ "model": cfg.model, "stream": true, "messages": messages }))
}

/// Handles one SSE or NDJSON line. Returns true when the provider signalled the end.
pub(crate) fn handle_line(
    provider: Provider,
    line: &str,
    out: &mut String,
    on_delta: &mut impl FnMut(&str),
) -> Result<bool, AiError> {
    let line = line.trim();
    // shortcut: one JSON object per `data:` line (what all 4 providers send); multi-line SSE data is not joined.
    let payload = match provider {
        Provider::Ollama => line,
        _ => match line.strip_prefix("data:") {
            Some(p) => p.trim_start(),
            None => return Ok(false),
        },
    };
    if payload.is_empty() {
        return Ok(false);
    }
    if payload == "[DONE]" {
        return Ok(true);
    }
    let Ok(v) = serde_json::from_str::<Value>(payload) else {
        return Ok(false);
    };
    if !v["error"].is_null() {
        // Gemini's in-stream errors carry the HTTP code (503 "high demand") in the body.
        let code = v["error"]["code"]
            .as_u64()
            .and_then(|c| u16::try_from(c).ok());
        return Err(classify(code, payload));
    }
    let (text, done) = parse_event(provider, &v);
    if !text.is_empty() {
        on_delta(&text);
        out.push_str(&text);
    }
    Ok(done)
}

fn parse_event(provider: Provider, v: &Value) -> (String, bool) {
    match provider {
        Provider::Gemini => {
            let text = v["candidates"][0]["content"]["parts"]
                .as_array()
                .map(|parts| {
                    parts
                        .iter()
                        .filter(|p| p["thought"] != json!(true))
                        .filter_map(|p| p["text"].as_str())
                        .collect()
                })
                .unwrap_or_default();
            (text, false)
        }
        Provider::Anthropic => match v["type"].as_str() {
            Some("content_block_delta") if v["delta"]["type"] == "text_delta" => {
                (v["delta"]["text"].as_str().unwrap_or("").to_string(), false)
            }
            Some("message_stop") => (String::new(), true),
            _ => (String::new(), false),
        },
        Provider::OpenAI | Provider::Compatible => (
            v["choices"][0]["delta"]["content"]
                .as_str()
                .unwrap_or("")
                .to_string(),
            false,
        ),
        Provider::Ollama => (
            v["message"]["content"].as_str().unwrap_or("").to_string(),
            v["done"] == json!(true),
        ),
    }
}

/// Maps an HTTP status (if any) and error body to an `AiError`.
pub(crate) fn classify(status: Option<u16>, body: &str) -> AiError {
    let b = body.to_ascii_lowercase();
    let has = |keys: &[&str]| keys.iter().any(|k| b.contains(k));
    let bad_key = has(&[
        "api_key_invalid",
        "api key not valid",
        "invalid_api_key",
        "incorrect api key",
        "invalid x-api-key",
        "authentication_error",
        "unauthenticated",
    ]);
    let quota = has(&[
        "resource_exhausted",
        "rate_limit",
        "insufficient_quota",
        "overloaded_error",
    ]);
    match status {
        Some(401 | 403) => AiError::BadKey,
        Some(429) => {
            crate::quota::note(body);
            AiError::Quota
        }
        Some(529) => AiError::Quota,
        Some(500 | 502 | 503 | 504) => AiError::Busy,
        _ if bad_key => AiError::BadKey,
        _ if quota => AiError::Quota,
        Some(s) => AiError::Other(format!(
            "the AI service answered with error {s} ({})",
            detail(body)
        )),
        None => AiError::Other(detail(body)),
    }
}

fn detail(body: &str) -> String {
    let v: Value = serde_json::from_str(body).unwrap_or(Value::Null);
    let msg = v["error"]["message"]
        .as_str()
        .or(v["error"].as_str())
        .unwrap_or(body)
        .trim();
    msg.chars().take(200).collect()
}
