//! AI providers and streaming: Gemini, Anthropic, OpenAI, Ollama.

use std::future::Future;
use std::sync::OnceLock;
use std::time::Duration;

use reqwest::{Client, Response};
pub use tokio_util::sync::CancellationToken;

pub mod agent;
pub mod ollama;
pub mod quota;
pub mod speech;
#[cfg(test)]
mod tests;
pub mod web;
mod wire;

pub const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
/// Longest wait for the response headers or the next chunk.
pub const IDLE_TIMEOUT: Duration = Duration::from_secs(30);
/// Spec section 6: one automatic retry after 5 s on quota.
pub const QUOTA_RETRY_DELAY: Duration = Duration::from_secs(5);
/// Ask's wait between bytes on a cloud model: a quiet Gemini once froze a run for the full 30 s.
pub const ASK_IDLE_TIMEOUT: Duration = Duration::from_secs(10);

/// How long Ask waits between bytes: short on cloud models (first token in 1-2 s), the usual 30 s
/// on local ones, which may still be loading the model.
pub fn ask_idle(provider: Provider) -> Duration {
    match provider {
        Provider::Ollama | Provider::Compatible => IDLE_TIMEOUT,
        _ => ASK_IDLE_TIMEOUT,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Provider {
    Gemini,
    Anthropic,
    OpenAI,
    Ollama,
    /// Any server that speaks OpenAI's chat API (llama.cpp's llama-server, LM Studio, vLLM), at
    /// the address in Settings; the key is optional (#240).
    Compatible,
}

impl Provider {
    /// The name the person knows it by.
    pub fn name(self) -> &'static str {
        match self {
            Provider::Gemini => "Gemini",
            Provider::Anthropic => "Claude",
            Provider::OpenAI => "OpenAI",
            Provider::Ollama => "Ollama",
            Provider::Compatible => "OpenAI-compatible",
        }
    }

    pub fn default_model(self) -> &'static str {
        match self {
            Provider::Gemini => "gemini-flash-lite-latest",
            Provider::Anthropic => "claude-haiku-5-5",
            Provider::OpenAI => "gpt-6-luna",
            Provider::Ollama => "llama3.2",
            // Empty: the server answers with the model it runs.
            Provider::Compatible => "",
        }
    }

    pub fn default_base_url(self) -> &'static str {
        match self {
            Provider::Gemini => "https://generativelanguage.googleapis.com",
            Provider::Anthropic => "https://api.anthropic.com",
            Provider::OpenAI => "https://api.openai.com",
            Provider::Ollama => "http://localhost:11434",
            // llama-server's default port.
            Provider::Compatible => "http://localhost:8080",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProviderConfig {
    pub provider: Provider,
    pub api_key: Option<String>,
    pub model: String,
    /// `None` uses `Provider::default_base_url`.
    pub base_url: Option<String>,
    /// Gemini only (`generationConfig.thinkingConfig.thinkingLevel`); other providers ignore it.
    pub thinking: Option<ThinkingLevel>,
    /// Other providers to try, in order, when this one stays busy or out of quota (#77).
    pub fallbacks: Vec<ProviderConfig>,
}

impl ProviderConfig {
    /// Config with the provider's default model and base URL.
    /// Gemini gets `Minimal` thinking for a fast first token.
    pub fn new(provider: Provider, api_key: Option<String>) -> Self {
        Self {
            provider,
            api_key,
            model: provider.default_model().to_string(),
            base_url: None,
            thinking: (provider == Provider::Gemini).then_some(ThinkingLevel::Minimal),
            fallbacks: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThinkingLevel {
    Minimal,
    Low,
    Medium,
    High,
}

impl ThinkingLevel {
    pub fn as_str(self) -> &'static str {
        match self {
            ThinkingLevel::Minimal => "minimal",
            ThinkingLevel::Low => "low",
            ThinkingLevel::Medium => "medium",
            ThinkingLevel::High => "high",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    User,
    Assistant,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Part {
    Text(String),
    Image {
        mime: String,
        data_b64: String,
    },
    Audio {
        mime: String,
        data_b64: String,
    },
    /// A PDF (or another document type the provider reads natively), with its file name.
    Document {
        mime: String,
        name: String,
        data_b64: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Message {
    pub role: Role,
    pub content: Vec<Part>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ChatRequest {
    pub system: Option<String>,
    pub messages: Vec<Message>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AiError {
    BadKey,
    Quota,
    /// The service is overloaded or down for a moment (HTTP 500, 502, 503, 504).
    Busy,
    /// No connection, or the provider stopped answering (idle timeout).
    Offline,
    Cancelled,
    /// Plain-words detail, shown after a short localized prefix.
    Other(String),
}

impl AiError {
    /// Plain-words message for the user (spec section 6). `lang` is en, fr, ar, es or de
    /// (a region suffix like `fr-FR` is fine); anything else falls back to English.
    pub fn user_message(&self, lang: &str) -> String {
        let lang = lang.split(['-', '_']).next().unwrap_or("en");
        let pick = |en: &str, fr: &str, ar: &str, es: &str, de: &str| {
            match lang {
                "fr" => fr,
                "ar" => ar,
                "es" => es,
                "de" => de,
                _ => en,
            }
            .to_string()
        };
        match self {
            AiError::BadKey => pick(
                "Your AI key isn't working.",
                "Ta clé IA ne fonctionne pas.",
                "مفتاح الذكاء الاصطناعي لا يعمل.",
                "Tu clave de IA no funciona.",
                "Dein KI-Schlüssel funktioniert nicht.",
            ),
            AiError::Quota => quota_message(quota::last_back(), lang),
            AiError::Busy => pick(
                "The AI is busy right now. Try again in a moment.",
                "L'IA est très sollicitée en ce moment. Réessaie dans un instant.",
                "الذكاء الاصطناعي مشغول الآن. حاول بعد لحظة.",
                "La IA está ocupada ahora mismo. Inténtalo de nuevo en un momento.",
                "Die KI ist gerade ausgelastet. Versuch es gleich nochmal.",
            ),
            AiError::Offline => pick(
                "Can't reach the AI. Check your internet connection.",
                "Impossible de joindre l'IA. Vérifie ta connexion internet.",
                "تعذّر الوصول إلى الذكاء الاصطناعي. تحقّق من اتصالك بالإنترنت.",
                "No se puede conectar con la IA. Revisa tu conexión a internet.",
                "Die KI ist nicht erreichbar. Prüf deine Internetverbindung.",
            ),
            AiError::Cancelled => pick(
                "Stopped.",
                "Arrêté.",
                "تم الإيقاف.",
                "Detenido.",
                "Gestoppt.",
            ),
            AiError::Other(detail) => {
                let prefix = pick(
                    "Something went wrong",
                    "Un problème est survenu",
                    "حدث خطأ",
                    "Algo salió mal",
                    "Etwas ist schiefgelaufen",
                );
                format!("{prefix}: {detail}")
            }
        }
    }
}

/// The quota message: when the refusal said when it comes back, that time (#191).
fn quota_message(back: Option<quota::QuotaBack>, lang: &str) -> String {
    let pick = |en: &str, fr: &str, ar: &str, es: &str, de: &str| {
        match lang.split(['-', '_']).next().unwrap_or("en") {
            "fr" => fr,
            "ar" => ar,
            "es" => es,
            "de" => de,
            _ => en,
        }
        .to_string()
    };
    match back {
        // In the person's local time.
        Some(b) if b.daily => {
            let at = quota::local_hhmm(b.at);
            pick(
                "You used today's free AI. It comes back at {at}.",
                "Tu as utilisé l'IA gratuite du jour. Elle revient à {at}.",
                "استخدمت حصة الذكاء الاصطناعي المجانية لليوم. تعود عند {at}.",
                "Usaste la IA gratuita de hoy. Vuelve a las {at}.",
                "Du hast die kostenlose KI für heute aufgebraucht. Sie ist um {at} wieder da.",
            )
            .replace("{at}", &at)
        }
        Some(b) => {
            let at = quota::local_hhmm(b.at);
            pick(
                "You hit the AI's per-minute limit. Try again at {at}.",
                "Tu as atteint la limite par minute de l'IA. Réessaie à {at}.",
                "بلغت حد الذكاء الاصطناعي في الدقيقة. حاول مجددًا عند {at}.",
                "Llegaste al límite por minuto de la IA. Inténtalo de nuevo a las {at}.",
                "Du hast das Minutenlimit der KI erreicht. Versuch es um {at} noch einmal.",
            )
            .replace("{at}", &at)
        }
        None => pick(
        "The AI is busy or you hit your limit. Try again soon or switch provider.",
        "L'IA est occupée ou ta limite est atteinte. Réessaie bientôt ou change de fournisseur.",
        "الذكاء الاصطناعي مشغول أو بلغت الحد. حاول بعد قليل أو غيّر المزوّد.",
        "La IA está ocupada o llegaste a tu límite. Inténtalo pronto o cambia de proveedor.",
        "Die KI ist ausgelastet oder dein Limit ist erreicht. Versuch es gleich nochmal oder wechsle den Anbieter.",
    ),
    }
}

impl std::fmt::Display for AiError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.user_message("en"))
    }
}

impl std::error::Error for AiError {}

/// Streams one answer. `on_delta` gets each text piece as it arrives; the full text is returned.
pub async fn stream(
    cfg: &ProviderConfig,
    req: &ChatRequest,
    cancel: &CancellationToken,
    on_delta: impl FnMut(&str),
) -> Result<String, AiError> {
    stream_with(client()?, cfg, req, cancel, on_delta, IDLE_TIMEOUT).await
}

/// Cheap authenticated call for onboarding. Ollama only checks that the server answers.
pub async fn validate_key(cfg: &ProviderConfig) -> Result<(), AiError> {
    validate_with(client()?, cfg, IDLE_TIMEOUT).await
}

/// GETs a small text resource (a download page, a `.sha256` file): (content type, text).
/// Err on a failed request or a status other than 2xx; the text is cut at `max_bytes`.
pub async fn get_text(
    url: &str,
    max_bytes: usize,
    wait: Duration,
) -> Result<(String, String), AiError> {
    let never = CancellationToken::new();
    let rb = client()?.get(url).timeout(wait);
    let resp = guard(&never, wait, rb.send()).await?;
    if !resp.status().is_success() {
        return Err(AiError::Other(format!("status {}", resp.status().as_u16())));
    }
    let ct = resp
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_ascii_lowercase();
    // A link may be a big file after all: read only up to the cap, then drop the connection.
    let mut resp = resp;
    let mut buf: Vec<u8> = Vec::new();
    while buf.len() < max_bytes {
        match guard(&never, wait, resp.chunk()).await? {
            Some(c) => buf.extend_from_slice(&c),
            None => break,
        }
    }
    buf.truncate(max_bytes);
    Ok((ct, String::from_utf8_lossy(&buf).into_owned()))
}

/// The model ids this provider offers for chat, from its own list endpoint (never a hard-coded
/// list, which would go stale). Empty when the provider lists none.
pub async fn list_models(cfg: &ProviderConfig) -> Result<Vec<String>, AiError> {
    let never = CancellationToken::new();
    let rb = wire::models_request(client()?, cfg)?;
    let resp = ollama::send(cfg, rb, &never, IDLE_TIMEOUT).await?;
    let resp = ok_or_error(resp, &never, IDLE_TIMEOUT).await?;
    let body = guard(&never, IDLE_TIMEOUT, resp.text()).await?;
    let v: serde_json::Value = serde_json::from_str(&body)
        .map_err(|_| AiError::Other("the model list was not readable".into()))?;
    Ok(wire::parse_models(cfg.provider, &v))
}

static USAGE_HOOK: OnceLock<fn(Provider, usize)> = OnceLock::new();

/// Sets what is called after every answered request, with the provider and the characters sent
/// and received (the app's usage meter, #78). Set once at start.
pub fn on_answered(f: fn(Provider, usize)) {
    let _ = USAGE_HOOK.set(f);
}

pub(crate) fn count(p: Provider, chars: usize) {
    if let Some(f) = USAGE_HOOK.get() {
        f(p, chars);
    }
}

/// The text characters in a request (pictures and audio are not counted).
fn req_chars(req: &ChatRequest) -> usize {
    let text = |p: &Part| match p {
        Part::Text(t) => t.chars().count(),
        _ => 0,
    };
    req.system.as_deref().map_or(0, |s| s.chars().count())
        + req
            .messages
            .iter()
            .flat_map(|m| m.content.iter())
            .map(text)
            .sum::<usize>()
}

/// Waits before the one retry of a busy model.
pub const BUSY_RETRY_DELAY: Duration = Duration::from_millis(1200);

/// Lighter models to try, in order, when `current` is busy or out of quota. Each Gemini model
/// has its own quota, so switching often works when waiting would not.
pub fn fallback_models(provider: Provider, current: &str) -> Vec<&'static str> {
    let all: &[&str] = match provider {
        Provider::Gemini => &["gemini-flash-lite-latest", "gemini-flash-latest"],
        _ => &[],
    };
    all.iter().copied().filter(|m| *m != current).collect()
}

/// The stronger model of the same provider for a hard job (#228), or None when `current` is not
/// one of the light defaults (a model the person picked is kept; OpenAI's names are not settled,
/// Ollama runs what is installed).
pub fn stronger_model(provider: Provider, current: &str) -> Option<&'static str> {
    let current = if current.trim().is_empty() {
        provider.default_model()
    } else {
        current.trim()
    };
    match (provider, current) {
        (Provider::Gemini, "gemini-flash-lite-latest") => Some("gemini-flash-latest"),
        (Provider::Anthropic, "claude-haiku-5-5") => Some("claude-sonnet-5-5"),
        _ => None,
    }
}

/// A finished answer and which model wrote it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Answer {
    pub text: String,
    pub model: String,
    /// The first model was busy or out of quota and a fallback answered.
    pub fell_back: bool,
    /// Who answered; another provider than the chosen one when that one was busy or out of quota.
    pub provider: Provider,
}

impl Answer {
    /// What the person is told answered, when it was not their own model: the model, or the
    /// provider and model when another provider stepped in.
    pub fn fallback_note(&self, chosen: Provider) -> Option<String> {
        match (self.fell_back, self.provider == chosen) {
            (false, _) => None,
            (true, true) => Some(self.model.clone()),
            (true, false) => Some(format!("{} ({})", self.provider.name(), self.model)),
        }
    }
}

#[derive(Clone, Copy)]
struct Delays {
    busy: Duration,
    quota: Duration,
}

/// Like `stream`, but a busy or rate-limited model does not end the request: a busy model gets one
/// short retry, a model out of quota hands over to the next one at once, and only then does the
/// error reach the person. Nothing is retried once text has started to arrive.
pub async fn stream_resilient(
    cfg: &ProviderConfig,
    req: &ChatRequest,
    cancel: &CancellationToken,
    on_delta: impl FnMut(&str),
) -> Result<Answer, AiError> {
    stream_resilient_within(cfg, req, cancel, IDLE_TIMEOUT, on_delta).await
}

/// `stream_resilient` with its own wait between bytes (Ask: `ask_idle`).
pub async fn stream_resilient_within(
    cfg: &ProviderConfig,
    req: &ChatRequest,
    cancel: &CancellationToken,
    idle: Duration,
    on_delta: impl FnMut(&str),
) -> Result<Answer, AiError> {
    let delays = Delays {
        busy: BUSY_RETRY_DELAY,
        quota: QUOTA_RETRY_DELAY,
    };
    stream_resilient_with(client()?, cfg, req, cancel, on_delta, idle, delays).await
}

/// The chosen provider with its lighter models, then each fallback provider the same way, while
/// they are busy or out of quota and nothing has streamed yet. A fallback that fails for another
/// reason (Ollama not running, a bad key) is skipped: the person hears the chosen provider's error.
async fn stream_resilient_with(
    client: &Client,
    cfg: &ProviderConfig,
    req: &ChatRequest,
    cancel: &CancellationToken,
    mut on_delta: impl FnMut(&str),
    idle: Duration,
    delays: Delays,
) -> Result<Answer, AiError> {
    // Atomic, not Cell: the future must stay Send.
    let started = std::sync::atomic::AtomicBool::new(false);
    let mut track = |t: &str| {
        started.store(true, std::sync::atomic::Ordering::Relaxed);
        on_delta(t)
    };
    let first = match one_provider(client, cfg, req, cancel, &mut track, idle, delays).await {
        Err(e @ (AiError::Busy | AiError::Quota))
            if !cfg.fallbacks.is_empty() && !started.load(std::sync::atomic::Ordering::Relaxed) =>
        {
            e
        }
        r => return r,
    };
    for next in &cfg.fallbacks {
        match one_provider(client, next, req, cancel, &mut track, idle, delays).await {
            Ok(a) => {
                return Ok(Answer {
                    fell_back: true,
                    ..a
                })
            }
            Err(AiError::Cancelled) => return Err(AiError::Cancelled),
            Err(e) if started.load(std::sync::atomic::Ordering::Relaxed) => return Err(e),
            Err(_) => {}
        }
    }
    Err(first)
}

async fn one_provider(
    client: &Client,
    cfg: &ProviderConfig,
    req: &ChatRequest,
    cancel: &CancellationToken,
    mut on_delta: impl FnMut(&str),
    idle: Duration,
    delays: Delays,
) -> Result<Answer, AiError> {
    let mut models = vec![cfg.model.clone()];
    models.extend(
        fallback_models(cfg.provider, &cfg.model)
            .into_iter()
            .map(String::from),
    );
    let last = models.len() - 1;
    let mut started = false;
    let mut failure = AiError::Offline;
    let mut quiet = false;
    for (i, model) in models.iter().enumerate() {
        let with_model = ProviderConfig {
            model: model.clone(),
            ..cfg.clone()
        };
        let mut retried = false;
        loop {
            let result = stream_with(
                client,
                &with_model,
                req,
                cancel,
                |t| {
                    started = true;
                    on_delta(t)
                },
                idle,
            )
            .await;
            let e = match result {
                Ok(text) => {
                    count(cfg.provider, req_chars(req) + text.chars().count());
                    return Ok(Answer {
                        text,
                        model: model.clone(),
                        fell_back: i > 0,
                        provider: cfg.provider,
                    });
                }
                Err(e @ (AiError::Busy | AiError::Quota)) if !started => e,
                // Quiet before any text (idle timeout): the next model at once, no retry here.
                // Once per request: a real outage should not wait out every model.
                Err(AiError::Offline) if !started && i < last && !quiet => {
                    (quiet, failure) = (true, AiError::Offline);
                    break;
                }
                Err(e) => return Err(e),
            };
            failure = e.clone();
            // Quota with a model left: switch now. Otherwise one retry of the same model.
            let wait = match (&e, i < last) {
                (AiError::Quota, true) => None,
                (AiError::Quota, false) => Some(delays.quota),
                _ => Some(delays.busy),
            };
            match wait {
                Some(w) if !retried => {
                    retried = true;
                    tokio::select! {
                        biased;
                        _ = cancel.cancelled() => return Err(AiError::Cancelled),
                        _ = tokio::time::sleep(w) => {}
                    }
                }
                _ => break,
            }
        }
    }
    Err(failure)
}

/// Runs `f`; on `Quota`, waits `delay` (use `QUOTA_RETRY_DELAY`) and runs it exactly once more.
pub async fn retry_on_quota<T, F, Fut>(delay: Duration, mut f: F) -> Result<T, AiError>
where
    F: FnMut() -> Fut,
    Fut: Future<Output = Result<T, AiError>>,
{
    match f().await {
        Err(AiError::Quota) => {
            tokio::time::sleep(delay).await;
            f().await
        }
        r => r,
    }
}

pub(crate) fn client() -> Result<&'static Client, AiError> {
    static CLIENT: OnceLock<Result<Client, String>> = OnceLock::new();
    CLIENT
        .get_or_init(|| build_client().map_err(|e| e.to_string()))
        .as_ref()
        .map_err(|e| AiError::Other(e.clone()))
}

fn build_client() -> reqwest::Result<Client> {
    // Err only means a provider is already installed, which is fine.
    let _ = rustls::crypto::ring::default_provider().install_default();
    Client::builder().connect_timeout(CONNECT_TIMEOUT).build()
}

async fn stream_with(
    client: &Client,
    cfg: &ProviderConfig,
    req: &ChatRequest,
    cancel: &CancellationToken,
    mut on_delta: impl FnMut(&str),
    idle: Duration,
) -> Result<String, AiError> {
    if cancel.is_cancelled() {
        return Err(AiError::Cancelled);
    }
    let mut resp = match send_stream(client, cfg, req, cancel, idle).await {
        // Some models reject the thinking level: retry once without it.
        Err(AiError::Other(m)) if cfg.thinking.is_some() && rejects_thinking(&m) => {
            let plain = ProviderConfig {
                thinking: None,
                ..cfg.clone()
            };
            send_stream(client, &plain, req, cancel, idle).await?
        }
        r => r?,
    };
    let mut buf: Vec<u8> = Vec::new();
    let mut out = String::new();
    loop {
        let chunk = guard(cancel, idle, resp.chunk()).await?;
        let eof = chunk.is_none();
        match chunk {
            Some(c) => buf.extend_from_slice(&c),
            None if buf.is_empty() => break,
            None => buf.push(b'\n'), // flush a last line without a newline
        }
        // A newline never splits a UTF-8 sequence, so whole lines decode safely.
        while let Some(i) = buf.iter().position(|&b| b == b'\n') {
            let line: Vec<u8> = buf.drain(..=i).collect();
            let line = String::from_utf8_lossy(&line);
            if wire::handle_line(cfg.provider, &line, &mut out, &mut on_delta)? {
                return Ok(out);
            }
        }
        if eof {
            break;
        }
    }
    Ok(out)
}

async fn send_stream(
    client: &Client,
    cfg: &ProviderConfig,
    req: &ChatRequest,
    cancel: &CancellationToken,
    idle: Duration,
) -> Result<Response, AiError> {
    ollama::note_used(cfg);
    let rb = wire::stream_request(client, cfg, req)?;
    ok_or_error(ollama::send(cfg, rb, cancel, idle).await?, cancel, idle).await
}

fn rejects_thinking(msg: &str) -> bool {
    msg.contains("error 400") && msg.to_ascii_lowercase().contains("thinking")
}

async fn validate_with(
    client: &Client,
    cfg: &ProviderConfig,
    idle: Duration,
) -> Result<(), AiError> {
    let never = CancellationToken::new();
    let rb = wire::validate_request(client, cfg)?;
    ok_or_error(ollama::send(cfg, rb, &never, idle).await?, &never, idle).await?;
    Ok(())
}

pub(crate) async fn ok_or_error(
    resp: Response,
    cancel: &CancellationToken,
    idle: Duration,
) -> Result<Response, AiError> {
    let status = resp.status();
    if status.is_success() {
        return Ok(resp);
    }
    let body = guard(cancel, idle, resp.text()).await.unwrap_or_default();
    Err(wire::classify(Some(status.as_u16()), &body))
}

/// Races `fut` against cancel and the idle timeout.
pub(crate) async fn guard<T>(
    cancel: &CancellationToken,
    idle: Duration,
    fut: impl Future<Output = reqwest::Result<T>>,
) -> Result<T, AiError> {
    tokio::select! {
        biased;
        _ = cancel.cancelled() => Err(AiError::Cancelled),
        r = tokio::time::timeout(idle, fut) => match r {
            Err(_) => Err(AiError::Offline),
            Ok(r) => r.map_err(from_reqwest),
        },
    }
}

fn from_reqwest(e: reqwest::Error) -> AiError {
    if e.is_connect() || e.is_timeout() || e.is_request() || e.is_body() {
        AiError::Offline
    } else {
        AiError::Other(e.to_string())
    }
}
