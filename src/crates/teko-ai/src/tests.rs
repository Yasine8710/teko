//! Tests against a local mock HTTP server. No real network.

use super::*;
use std::sync::atomic::{AtomicUsize, Ordering};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::sync::oneshot;

/// One-shot HTTP/1.1 server: captures the request, then writes `chunks` with small gaps.
/// `hang` keeps the socket open afterwards (for cancel and idle-timeout tests).
async fn mock(
    status: &'static str,
    chunks: Vec<&'static str>,
    hang: bool,
) -> (String, oneshot::Receiver<String>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = format!("http://{}", listener.local_addr().unwrap());
    let (tx, rx) = oneshot::channel();
    tokio::spawn(async move {
        let mut sock = read_request(&listener, tx).await;
        write_response(&mut sock, status, chunks).await;
        if hang {
            std::future::pending::<()>().await;
        }
    });
    (addr, rx)
}

/// Serves `responses` in order, one per connection; returns every captured request.
async fn mock_seq(
    responses: Vec<(&'static str, Vec<&'static str>)>,
) -> (String, tokio::task::JoinHandle<Vec<String>>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = format!("http://{}", listener.local_addr().unwrap());
    let task = tokio::spawn(async move {
        let mut reqs = Vec::new();
        for (status, chunks) in responses {
            let (tx, rx) = oneshot::channel();
            let mut sock = read_request(&listener, tx).await;
            write_response(&mut sock, status, chunks).await;
            reqs.push(rx.await.unwrap());
        }
        reqs
    });
    (addr, task)
}

async fn write_response(sock: &mut tokio::net::TcpStream, status: &str, chunks: Vec<&str>) {
    let head = format!(
        "HTTP/1.1 {status}\r\ncontent-type: text/event-stream\r\nconnection: close\r\n\r\n"
    );
    sock.write_all(head.as_bytes()).await.unwrap();
    for c in chunks {
        sock.write_all(c.as_bytes()).await.unwrap();
        sock.flush().await.unwrap();
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

async fn read_request(
    listener: &TcpListener,
    tx: oneshot::Sender<String>,
) -> tokio::net::TcpStream {
    {
        let (mut sock, _) = listener.accept().await.unwrap();
        let mut buf = Vec::new();
        let mut tmp = [0u8; 4096];
        let head_end = loop {
            let n = sock.read(&mut tmp).await.unwrap();
            buf.extend_from_slice(&tmp[..n]);
            if let Some(i) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                break i + 4;
            }
        };
        let head = String::from_utf8_lossy(&buf[..head_end]).to_ascii_lowercase();
        let len: usize = head
            .lines()
            .find_map(|l| l.strip_prefix("content-length:"))
            .map(|v| v.trim().parse().unwrap())
            .unwrap_or(0);
        while buf.len() < head_end + len {
            let n = sock.read(&mut tmp).await.unwrap();
            buf.extend_from_slice(&tmp[..n]);
        }
        let _ = tx.send(String::from_utf8_lossy(&buf).into_owned());
        sock
    }
}

const GEMINI_HI: &str =
    "data: {\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"Hi\"}]}}]}\n\n";

#[tokio::test]
async fn gemini_sends_minimal_thinking_level() {
    let (base, req_rx) = mock("200 OK", vec![GEMINI_HI], false).await;
    let (r, _) = run(&cfg(Provider::Gemini, &base), &hello(), IDLE_TIMEOUT).await;
    assert_eq!(r.unwrap(), "Hi");
    let req = req_rx.await.unwrap();
    assert!(
        req.contains("\"generationConfig\":{\"thinkingConfig\":{\"thinkingLevel\":\"minimal\"}}")
    );
}

#[tokio::test]
async fn gemini_retries_once_without_rejected_thinking() {
    let (base, task) = mock_seq(vec![
        (
            "400 Bad Request",
            vec!["{\"error\":{\"code\":400,\"message\":\"Thinking level is not supported for this model.\",\"status\":\"INVALID_ARGUMENT\"}}"],
        ),
        ("200 OK", vec![GEMINI_HI]),
    ])
    .await;
    let (r, deltas) = run(&cfg(Provider::Gemini, &base), &hello(), IDLE_TIMEOUT).await;
    assert_eq!(r.unwrap(), "Hi");
    assert_eq!(deltas, ["Hi"]);
    let reqs = task.await.unwrap();
    assert!(reqs[0].contains("thinkingLevel"));
    assert!(!reqs[1].contains("thinkingConfig"));
}

#[tokio::test]
async fn other_providers_ignore_thinking() {
    assert_eq!(
        ProviderConfig::new(Provider::Gemini, None).thinking,
        Some(ThinkingLevel::Minimal)
    );
    let (base, req_rx) = mock("200 OK", vec!["data: [DONE]\n\n"], false).await;
    let c = ProviderConfig {
        thinking: Some(ThinkingLevel::High),
        ..cfg(Provider::OpenAI, &base)
    };
    let (r, _) = run(&c, &hello(), IDLE_TIMEOUT).await;
    assert_eq!(r.unwrap(), "");
    assert!(!req_rx.await.unwrap().contains("thinking"));
}

fn cfg(provider: Provider, base: &str) -> ProviderConfig {
    ProviderConfig {
        base_url: Some(base.to_string()),
        ..ProviderConfig::new(provider, Some("k".into()))
    }
}

fn hello() -> ChatRequest {
    ChatRequest {
        system: Some("Be brief.".into()),
        messages: vec![Message {
            role: Role::User,
            content: vec![
                Part::Text("hi".into()),
                Part::Image {
                    mime: "image/png".into(),
                    data_b64: "AAAA".into(),
                },
            ],
        }],
    }
}

async fn run(
    cfg: &ProviderConfig,
    req: &ChatRequest,
    idle: Duration,
) -> (Result<String, AiError>, Vec<String>) {
    let client = build_client().unwrap();
    let mut deltas = Vec::new();
    let r = stream_with(
        &client,
        cfg,
        req,
        &CancellationToken::new(),
        |d| deltas.push(d.to_string()),
        idle,
    )
    .await;
    (r, deltas)
}

#[tokio::test]
async fn gemini_streams_sse_split_across_chunks() {
    let (base, req_rx) = mock(
        "200 OK",
        vec![
            "data: {\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"Hel\"}],\"role\":\"model\"}}]}\r\n\r\ndata: {\"candid",
            "ates\":[{\"content\":{\"parts\":[{\"text\":\"think\",\"thought\":true},{\"text\":\"lo \u{e9}\"}]}}]}\r\n\r\n",
        ],
        false,
    )
    .await;
    let (r, deltas) = run(&cfg(Provider::Gemini, &base), &hello(), IDLE_TIMEOUT).await;
    assert_eq!(r.unwrap(), "Hello \u{e9}");
    assert_eq!(deltas, ["Hel", "lo \u{e9}"]);
    let req = req_rx.await.unwrap();
    assert!(req.starts_with(
        "POST /v1beta/models/gemini-flash-lite-latest:streamGenerateContent?alt=sse HTTP/1.1"
    ));
    assert!(req.contains("x-goog-api-key: k"));
    assert!(req.contains("\"system_instruction\":{\"parts\":[{\"text\":\"Be brief.\"}]}"));
    assert!(req.contains("\"inline_data\":{\"data\":\"AAAA\",\"mime_type\":\"image/png\"}"));
}

#[tokio::test]
async fn anthropic_streams_text_deltas_only() {
    let (base, req_rx) = mock(
        "200 OK",
        vec![
            "event: message_start\ndata: {\"type\":\"message_start\",\"message\":{\"id\":\"m\"}}\n\n",
            "event: ping\ndata: {\"type\":\"ping\"}\n\n",
            "event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"thinking_delta\",\"thinking\":\"hmm\"}}\n\n",
            "event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":1,\"delta\":{\"type\":\"text_delta\",\"text\":\"Hi\"}}\n\n",
            "event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":1,\"delta\":{\"type\":\"text_delta\",\"text\":\" there\"}}\n\n",
            "event: message_stop\ndata: {\"type\":\"message_stop\"}\n\n",
        ],
        true, // message_stop must end the stream even if the socket stays open
    )
    .await;
    let (r, deltas) = run(&cfg(Provider::Anthropic, &base), &hello(), IDLE_TIMEOUT).await;
    assert_eq!(r.unwrap(), "Hi there");
    assert_eq!(deltas, ["Hi", " there"]);
    let req = req_rx.await.unwrap();
    assert!(req.starts_with("POST /v1/messages HTTP/1.1"));
    assert!(req.contains("x-api-key: k"));
    assert!(req.contains("anthropic-version: 2023-06-01"));
    assert!(req.contains("\"model\":\"claude-haiku-5-5\""));
    assert!(req.contains("\"system\":\"Be brief.\""));
    assert!(req.contains(
        "\"source\":{\"data\":\"AAAA\",\"media_type\":\"image/png\",\"type\":\"base64\"}"
    ));
}

#[tokio::test]
async fn openai_streams_until_done_marker() {
    let (base, req_rx) = mock(
        "200 OK",
        vec![
            "data: {\"choices\":[{\"index\":0,\"delta\":{\"role\":\"assistant\",\"content\":\"\"}}]}\n\n",
            "data: {\"choices\":[{\"index\":0,\"delta\":{\"content\":\"Bon\"}}]}\n\n",
            "data: {\"choices\":[{\"index\":0,\"delta\":{\"content\":\"jour\"},\"finish_reason\":null}]}\n\n",
            "data: {\"choices\":[{\"index\":0,\"delta\":{},\"finish_reason\":\"stop\"}]}\n\ndata: [DONE]\n\n",
        ],
        true,
    )
    .await;
    let (r, deltas) = run(&cfg(Provider::OpenAI, &base), &hello(), IDLE_TIMEOUT).await;
    assert_eq!(r.unwrap(), "Bonjour");
    assert_eq!(deltas, ["Bon", "jour"]);
    let req = req_rx.await.unwrap();
    assert!(req.starts_with("POST /v1/chat/completions HTTP/1.1"));
    assert!(req.contains("authorization: Bearer k"));
    assert!(req.contains("\"model\":\"gpt-6-luna\""));
    assert!(req.contains("\"url\":\"data:image/png;base64,AAAA\""));
    assert!(req.contains("{\"content\":\"Be brief.\",\"role\":\"system\"}"));
}

#[tokio::test]
async fn ollama_streams_ndjson_without_key() {
    let (base, req_rx) = mock(
        "200 OK",
        vec![
            "{\"model\":\"llama3.2\",\"message\":{\"role\":\"assistant\",\"content\":\"Ho\"},\"done\":false}\n",
            "{\"model\":\"llama3.2\",\"message\":{\"role\":\"assistant\",\"content\":\"la\"},\"done\":false}\n{\"model\":\"llama3.2\",\"message\":{\"role\":\"assistant\",\"content\":\"\"},\"done\":true}\n",
        ],
        true,
    )
    .await;
    let c = ProviderConfig {
        api_key: None,
        ..cfg(Provider::Ollama, &base)
    };
    let (r, deltas) = run(&c, &hello(), IDLE_TIMEOUT).await;
    assert_eq!(r.unwrap(), "Hola");
    assert_eq!(deltas, ["Ho", "la"]);
    let req = req_rx.await.unwrap();
    assert!(req.starts_with("POST /api/chat HTTP/1.1"));
    assert!(req.contains("\"images\":[\"AAAA\"]"));
    assert!(!req.to_ascii_lowercase().contains("authorization"));
}

#[tokio::test]
async fn ollama_error_line_is_reported() {
    let (base, _rx) = mock("200 OK", vec!["{\"error\":\"model 'x' not found\"}"], false).await;
    let c = cfg(Provider::Ollama, &base);
    let (r, _) = run(&c, &hello(), IDLE_TIMEOUT).await;
    assert_eq!(r, Err(AiError::Other("model 'x' not found".into())));
}

#[tokio::test]
async fn http_401_is_bad_key() {
    let (base, _rx) = mock(
        "401 Unauthorized",
        vec!["{\"type\":\"error\",\"error\":{\"type\":\"authentication_error\",\"message\":\"invalid x-api-key\"}}"],
        false,
    )
    .await;
    let (r, _) = run(&cfg(Provider::Anthropic, &base), &hello(), IDLE_TIMEOUT).await;
    assert_eq!(r, Err(AiError::BadKey));
}

#[tokio::test]
async fn gemini_400_invalid_key_is_bad_key() {
    let (base, _rx) = mock(
        "400 Bad Request",
        vec!["{\"error\":{\"code\":400,\"message\":\"API key not valid. Please pass a valid API key.\",\"status\":\"INVALID_ARGUMENT\",\"details\":[{\"reason\":\"API_KEY_INVALID\"}]}}"],
        false,
    )
    .await;
    let (r, _) = run(&cfg(Provider::Gemini, &base), &hello(), IDLE_TIMEOUT).await;
    assert_eq!(r, Err(AiError::BadKey));
}

#[tokio::test]
async fn http_429_is_quota() {
    let (base, _rx) = mock(
        "429 Too Many Requests",
        vec!["{\"error\":{\"message\":\"Rate limit reached\",\"type\":\"requests\",\"code\":\"rate_limit_exceeded\"}}"],
        false,
    )
    .await;
    let (r, _) = run(&cfg(Provider::OpenAI, &base), &hello(), IDLE_TIMEOUT).await;
    assert_eq!(r, Err(AiError::Quota));
}

#[tokio::test]
async fn a_plain_client_error_keeps_its_detail() {
    let (base, _rx) = mock(
        "400 Bad Request",
        vec!["{\"error\":{\"message\":\"boom\"}}"],
        false,
    )
    .await;
    let (r, _) = run(&cfg(Provider::Gemini, &base), &hello(), IDLE_TIMEOUT).await;
    assert_eq!(
        r,
        Err(AiError::Other(
            "the AI service answered with error 400 (boom)".into()
        ))
    );
}

#[tokio::test]
async fn mid_stream_overload_event_is_quota() {
    let (base, _rx) = mock(
        "200 OK",
        vec![
            "data: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"Hi\"}}\n\n",
            "event: error\ndata: {\"type\":\"error\",\"error\":{\"type\":\"overloaded_error\",\"message\":\"Overloaded\"}}\n\n",
        ],
        true,
    )
    .await;
    let (r, deltas) = run(&cfg(Provider::Anthropic, &base), &hello(), IDLE_TIMEOUT).await;
    assert_eq!(r, Err(AiError::Quota));
    assert_eq!(deltas, ["Hi"]);
}

#[tokio::test]
async fn connection_refused_is_offline() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    drop(listener);
    let (r, _) = run(&cfg(Provider::Gemini, &base), &hello(), IDLE_TIMEOUT).await;
    assert_eq!(r, Err(AiError::Offline));
}

#[tokio::test]
async fn idle_timeout_between_chunks_is_offline() {
    let (base, _rx) = mock(
        "200 OK",
        vec!["data: {\"choices\":[{\"delta\":{\"content\":\"a\"}}]}\n\n"],
        true,
    )
    .await;
    let started = std::time::Instant::now();
    let (r, deltas) = run(
        &cfg(Provider::OpenAI, &base),
        &hello(),
        Duration::from_millis(300),
    )
    .await;
    assert_eq!(r, Err(AiError::Offline));
    assert_eq!(deltas, ["a"]);
    assert!(started.elapsed() < Duration::from_secs(5));
}

#[tokio::test]
async fn cancel_mid_stream_stops_at_once() {
    let (base, _rx) = mock(
        "200 OK",
        vec!["data: {\"choices\":[{\"delta\":{\"content\":\"a\"}}]}\n\n"],
        true,
    )
    .await;
    let client = build_client().unwrap();
    let cancel = CancellationToken::new();
    let mut deltas = Vec::new();
    let r = stream_with(
        &client,
        &cfg(Provider::OpenAI, &base),
        &hello(),
        &cancel,
        |d| {
            deltas.push(d.to_string());
            cancel.cancel();
        },
        IDLE_TIMEOUT,
    )
    .await;
    assert_eq!(r, Err(AiError::Cancelled));
    assert_eq!(deltas, ["a"]);
}

#[tokio::test]
async fn already_cancelled_sends_nothing() {
    let cancel = CancellationToken::new();
    cancel.cancel();
    let c = cfg(Provider::Gemini, "http://127.0.0.1:1");
    let r = stream(&c, &hello(), &cancel, |_| {}).await;
    assert_eq!(r, Err(AiError::Cancelled));
}

#[tokio::test]
async fn missing_key_is_bad_key_without_network() {
    for p in [Provider::Gemini, Provider::Anthropic, Provider::OpenAI] {
        let c = ProviderConfig {
            api_key: Some("  ".into()),
            ..cfg(p, "http://127.0.0.1:1")
        };
        let (r, _) = run(&c, &hello(), IDLE_TIMEOUT).await;
        assert_eq!(r, Err(AiError::BadKey), "{p:?}");
    }
}

#[tokio::test]
async fn audio_is_rejected_by_providers_that_cannot_take_it() {
    let req = ChatRequest {
        system: None,
        messages: vec![Message {
            role: Role::User,
            content: vec![Part::Audio {
                mime: "audio/wav".into(),
                data_b64: "AAAA".into(),
            }],
        }],
    };
    for p in [Provider::Anthropic, Provider::OpenAI, Provider::Ollama] {
        let (r, _) = run(&cfg(p, "http://127.0.0.1:1"), &req, IDLE_TIMEOUT).await;
        assert!(
            matches!(&r, Err(AiError::Other(m)) if m.contains("can't listen to audio")),
            "{p:?}: {r:?}"
        );
    }
}

#[tokio::test]
async fn a_pdf_goes_as_each_providers_document_part_and_ollama_refuses_it() {
    let req = ChatRequest {
        system: None,
        messages: vec![Message {
            role: Role::User,
            content: vec![
                Part::Text("sum it up".into()),
                Part::Document {
                    mime: "application/pdf".into(),
                    name: "r.pdf".into(),
                    data_b64: "JVBE".into(),
                },
            ],
        }],
    };
    let (r, _) = run(
        &cfg(Provider::Ollama, "http://127.0.0.1:1"),
        &req,
        IDLE_TIMEOUT,
    )
    .await;
    assert!(
        matches!(&r, Err(AiError::Other(m)) if m.contains("can't read PDF")),
        "{r:?}"
    );
    let ok = "data: [DONE]\n\n";
    for (p, want) in [
        (
            Provider::Gemini,
            "\"inline_data\":{\"data\":\"JVBE\",\"mime_type\":\"application/pdf\"}",
        ),
        (
            Provider::Anthropic,
            "{\"source\":{\"data\":\"JVBE\",\"media_type\":\"application/pdf\",\"type\":\"base64\"},\"type\":\"document\"}",
        ),
        (
            Provider::OpenAI,
            "{\"file\":{\"file_data\":\"data:application/pdf;base64,JVBE\",\"filename\":\"r.pdf\"},\"type\":\"file\"}",
        ),
    ] {
        let (base, req_rx) = mock("200 OK", vec![ok], false).await;
        let _ = run(&cfg(p, &base), &req, Duration::from_millis(300)).await;
        let sent = req_rx.await.unwrap();
        assert!(sent.contains(want), "{p:?}: {sent}");
    }
}

#[tokio::test]
async fn validate_key_ok_and_bad() {
    let client = build_client().unwrap();
    let (base, req_rx) = mock(
        "200 OK",
        vec!["{\"name\":\"models/gemini-3.8-flash\"}"],
        false,
    )
    .await;
    assert_eq!(
        validate_with(&client, &cfg(Provider::Gemini, &base), IDLE_TIMEOUT).await,
        Ok(())
    );
    let req = req_rx.await.unwrap();
    assert!(req.starts_with("GET /v1beta/models/gemini-flash-lite-latest HTTP/1.1"));
    assert!(req.contains("x-goog-api-key: k"));

    let (base, req_rx) = mock("401 Unauthorized", vec!["{}"], false).await;
    let r = validate_with(&client, &cfg(Provider::OpenAI, &base), IDLE_TIMEOUT).await;
    assert_eq!(r, Err(AiError::BadKey));
    assert!(req_rx.await.unwrap().starts_with("GET /v1/models HTTP/1.1"));
}

#[tokio::test]
async fn quota_retries_exactly_once() {
    let calls = AtomicUsize::new(0);
    let r = retry_on_quota(Duration::from_millis(1), || async {
        if calls.fetch_add(1, Ordering::SeqCst) == 0 {
            Err(AiError::Quota)
        } else {
            Ok("done")
        }
    })
    .await;
    assert_eq!(r, Ok("done"));
    assert_eq!(calls.load(Ordering::SeqCst), 2);

    let calls = AtomicUsize::new(0);
    let r: Result<(), _> = retry_on_quota(Duration::from_millis(1), || async {
        calls.fetch_add(1, Ordering::SeqCst);
        Err(AiError::Quota)
    })
    .await;
    assert_eq!(r, Err(AiError::Quota));
    assert_eq!(calls.load(Ordering::SeqCst), 2);
}

#[tokio::test]
async fn other_errors_are_not_retried() {
    let calls = AtomicUsize::new(0);
    let r: Result<(), _> = retry_on_quota(Duration::from_secs(60), || async {
        calls.fetch_add(1, Ordering::SeqCst);
        Err(AiError::BadKey)
    })
    .await;
    assert_eq!(r, Err(AiError::BadKey));
    assert_eq!(calls.load(Ordering::SeqCst), 1);
}

#[test]
fn user_messages_cover_five_languages() {
    let errors = [
        AiError::BadKey,
        AiError::Quota,
        AiError::Offline,
        AiError::Cancelled,
        AiError::Other("x".into()),
    ];
    for e in &errors {
        let en = e.user_message("en");
        for lang in ["fr", "ar", "es", "de"] {
            let m = e.user_message(lang);
            assert!(!m.is_empty() && m != en, "{e:?} {lang}");
        }
        assert_eq!(e.user_message("xx"), en);
    }
    assert_eq!(
        AiError::BadKey.user_message("en"),
        "Your AI key isn't working."
    );
    assert_eq!(
        AiError::BadKey.user_message("fr-FR"),
        AiError::BadKey.user_message("fr")
    );
    assert!(AiError::Other("Ollama can't listen".into())
        .user_message("de")
        .ends_with(": Ollama can't listen"));
}

#[test]
fn default_models() {
    let c = ProviderConfig::new(Provider::Gemini, None);
    assert_eq!(c.model, "gemini-flash-lite-latest");
    assert_eq!(c.base_url, None);
    assert_eq!(Provider::Anthropic.default_model(), "claude-haiku-5-5");
    assert_eq!(Provider::OpenAI.default_model(), "gpt-6-luna");
    assert_eq!(Provider::Ollama.default_model(), "llama3.2");
}

#[test]
fn parse_models_per_provider() {
    use serde_json::json;
    let g = json!({"models":[
        {"name":"models/gemini-b","supportedGenerationMethods":["generateContent"]},
        {"name":"models/embed-x","supportedGenerationMethods":["embedContent"]},
        {"name":"models/gemini-a","supportedGenerationMethods":["generateContent","countTokens"]}]});
    assert_eq!(
        wire::parse_models(Provider::Gemini, &g),
        ["gemini-a", "gemini-b"]
    );
    let a = json!({"data":[{"id":"claude-z"},{"id":"claude-a"}]});
    assert_eq!(
        wire::parse_models(Provider::Anthropic, &a),
        ["claude-a", "claude-z"]
    );
    let o = json!({"data":[{"id":"gpt-x"},{"id":"text-embedding-3"},{"id":"whisper-1"},{"id":"gpt-image-1"}]});
    assert_eq!(wire::parse_models(Provider::OpenAI, &o), ["gpt-x"]);
    let l = json!({"models":[{"name":"llama3.2:latest"},{"name":"qwen3:8b"}]});
    assert_eq!(
        wire::parse_models(Provider::Ollama, &l),
        ["llama3.2:latest", "qwen3:8b"]
    );
    assert!(wire::parse_models(Provider::OpenAI, &json!({})).is_empty());
}

#[tokio::test]
async fn list_models_reads_the_endpoint_and_maps_errors() {
    let (base, req_rx) = mock(
        "200 OK",
        vec!["{\"models\":[{\"name\":\"mistral:7b\"}]}"],
        false,
    )
    .await;
    let got = list_models(&cfg(Provider::Ollama, &base)).await;
    assert_eq!(got, Ok(vec!["mistral:7b".to_string()]));
    assert!(req_rx.await.unwrap().starts_with("GET /api/tags HTTP/1.1"));

    let (base, req_rx) = mock("401 Unauthorized", vec!["{}"], false).await;
    assert_eq!(
        list_models(&cfg(Provider::Anthropic, &base)).await,
        Err(AiError::BadKey)
    );
    let req = req_rx.await.unwrap();
    assert!(
        req.starts_with("GET /v1/models?limit=1000 HTTP/1.1"),
        "{req}"
    );
    assert!(req.contains("x-api-key: k"));

    let (base, _) = mock("200 OK", vec!["not json"], false).await;
    assert!(matches!(
        list_models(&cfg(Provider::OpenAI, &base)).await,
        Err(AiError::Other(_))
    ));
}

// ---------- OpenAI-compatible server (#240) ----------

#[tokio::test]
async fn compatible_server_streams_without_a_key_and_takes_a_v1_address() {
    let (base, req_rx) = mock(
        "200 OK",
        vec!["data: {\"choices\":[{\"delta\":{\"content\":\"hi\"}}]}\n\ndata: [DONE]\n\n"],
        true,
    )
    .await;
    let c = ProviderConfig {
        base_url: Some(format!("{base}/v1/")),
        ..ProviderConfig::new(Provider::Compatible, None)
    };
    let (r, _) = run(&c, &hello(), IDLE_TIMEOUT).await;
    assert_eq!(r.unwrap(), "hi");
    let req = req_rx.await.unwrap();
    assert!(
        req.starts_with("POST /v1/chat/completions HTTP/1.1"),
        "{req}"
    );
    assert!(!req.to_ascii_lowercase().contains("authorization"), "{req}");
    assert!(
        req.contains("\"model\":\"\""),
        "empty model: the server's own"
    );
}

#[tokio::test]
async fn compatible_server_sends_a_key_when_one_is_saved_and_lists_models() {
    let (base, req_rx) = mock(
        "200 OK",
        vec![r#"{"data":[{"id":"qwen3-8b"},{"id":"nomic-embedding"}]}"#],
        false,
    )
    .await;
    let models = list_models(&cfg(Provider::Compatible, &base))
        .await
        .unwrap();
    assert_eq!(models, ["qwen3-8b"]);
    let req = req_rx.await.unwrap();
    assert!(req.starts_with("GET /v1/models HTTP/1.1"), "{req}");
    assert!(req.contains("authorization: Bearer k"));
}

#[tokio::test]
async fn compatible_server_refuses_pdfs_before_sending() {
    let mut req = hello();
    req.messages[0].content.push(Part::Document {
        mime: "application/pdf".into(),
        name: "a.pdf".into(),
        data_b64: "AAAA".into(),
    });
    let c = ProviderConfig::new(Provider::Compatible, None);
    let (r, _) = run(&c, &req, IDLE_TIMEOUT).await;
    assert!(matches!(r, Err(AiError::Other(m)) if m.contains("PDF")));
    assert_eq!(Provider::Compatible.name(), "OpenAI-compatible");
    assert!(!speech::has_voice(Provider::Compatible));
}

/// Live check on a real server (#240), e.g. `llama-server -m model.gguf --jinja`:
/// `TEKO_COMPAT_URL=http://localhost:8080 cargo test -p teko-ai compatible_live -- --ignored`.
#[tokio::test]
#[ignore]
async fn compatible_live() {
    let url = std::env::var("TEKO_COMPAT_URL").expect("set TEKO_COMPAT_URL");
    let c = ProviderConfig {
        base_url: Some(url),
        ..ProviderConfig::new(Provider::Compatible, None)
    };
    validate_key(&c).await.expect("validate");
    let models = list_models(&c).await.expect("models");
    println!("models: {models:?}");
    let req = ChatRequest {
        system: Some("Answer in one short sentence.".into()),
        messages: vec![Message {
            role: Role::User,
            content: vec![Part::Text("What colour is the sky on a clear day?".into())],
        }],
    };
    let (r, deltas) = run(&c, &req, Duration::from_secs(120)).await;
    let text = r.expect("stream");
    println!("answer ({} deltas): {text}", deltas.len());
    assert!(!text.trim().is_empty() && deltas.len() > 1);
    let tools = serde_json::json!([{"functionDeclarations": [{"name": "set_volume", "description": "Set the volume",
        "parameters": {"type": "object", "properties": {"level": {"type": "integer"}}, "required": ["level"]}}]}]);
    let calls = agent::plan(
        &c,
        "Call the function that does what the person asks.",
        &tools,
        agent::Input::Text("set the volume to 5"),
        &CancellationToken::new(),
    )
    .await
    .expect("plan");
    println!("calls: {calls:?}");
    assert_eq!(calls.first().map(|f| f.name.as_str()), Some("set_volume"));
}

// ---------- resilience: busy, quota and fallback ----------

const OK_STREAM: &str = "data: {\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"hello\"}],\"role\":\"model\"}}]}\r\n\r\n";
const FAST: Delays = Delays {
    busy: Duration::from_millis(1),
    quota: Duration::from_millis(1),
};

async fn resilient(
    base: &str,
    provider: Provider,
    model: &str,
) -> (Result<Answer, AiError>, Vec<String>) {
    let client = build_client().unwrap();
    let cfg = ProviderConfig {
        model: model.into(),
        ..cfg(provider, base)
    };
    let mut deltas = Vec::new();
    let r = stream_resilient_with(
        &client,
        &cfg,
        &hello(),
        &CancellationToken::new(),
        |d| deltas.push(d.to_string()),
        IDLE_TIMEOUT,
        FAST,
    )
    .await;
    (r, deltas)
}

fn model_of(req: &str) -> String {
    let line = req.lines().next().unwrap_or("");
    line.split("/models/")
        .nth(1)
        .and_then(|r| r.split(':').next())
        .unwrap_or("")
        .to_string()
}

const BUSY_BODY: &str = "{\"error\":{\"code\":503,\"message\":\"This model is currently experiencing high demand.\",\"status\":\"UNAVAILABLE\"}}";

#[tokio::test]
async fn a_busy_model_is_retried_once_on_the_same_model() {
    let (base, reqs) = mock_seq(vec![
        ("503 Service Unavailable", vec![BUSY_BODY]),
        ("200 OK", vec![OK_STREAM]),
    ])
    .await;
    let (r, deltas) = resilient(&base, Provider::Gemini, "gemini-flash-lite-latest").await;
    let a = r.unwrap();
    assert_eq!(
        (a.text.as_str(), a.fell_back, a.model.as_str()),
        ("hello", false, "gemini-flash-lite-latest")
    );
    assert_eq!(deltas, ["hello"]);
    let reqs = reqs.await.unwrap();
    assert_eq!(
        reqs.iter().map(|r| model_of(r)).collect::<Vec<_>>(),
        ["gemini-flash-lite-latest", "gemini-flash-lite-latest"]
    );
}

// Gemini sends "high demand" inside a 200 stream, not as a 503 status: it is still busy.
#[tokio::test]
async fn a_busy_error_inside_the_stream_is_retried() {
    let (base, reqs) = mock_seq(vec![
        ("200 OK", vec!["data: {\"error\":{\"code\":503,\"message\":\"This model is currently experiencing high demand.\",\"status\":\"UNAVAILABLE\"}}\r\n\r\n"]),
        ("200 OK", vec![OK_STREAM]),
    ])
    .await;
    let (r, _) = resilient(&base, Provider::Gemini, "gemini-flash-lite-latest").await;
    assert_eq!(r.unwrap().text, "hello");
    assert_eq!(reqs.await.unwrap().len(), 2);
}

// A model that goes quiet before any text hands over to the next model once.
#[tokio::test]
async fn a_silent_model_hands_over_to_the_next_one() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move {
        let (tx, rx) = oneshot::channel();
        let mut quiet = read_request(&listener, tx).await;
        write_response(&mut quiet, "200 OK", vec![]).await;
        let first = model_of(&rx.await.unwrap());
        let (tx, rx) = oneshot::channel();
        let mut sock = read_request(&listener, tx).await;
        write_response(&mut sock, "200 OK", vec![OK_STREAM]).await;
        drop(quiet);
        (first, model_of(&rx.await.unwrap()))
    });
    let client = build_client().unwrap();
    let cfg = ProviderConfig {
        model: "gemini-flash-lite-latest".into(),
        ..cfg(Provider::Gemini, &base)
    };
    let started = std::time::Instant::now();
    let r = stream_resilient_with(
        &client,
        &cfg,
        &hello(),
        &CancellationToken::new(),
        |_| {},
        Duration::from_millis(300),
        FAST,
    )
    .await;
    let a = r.unwrap();
    assert_eq!(
        (a.text.as_str(), a.model.as_str()),
        ("hello", "gemini-flash-latest")
    );
    assert!(started.elapsed() < Duration::from_secs(3));
    assert_eq!(
        server.await.unwrap(),
        (
            "gemini-flash-lite-latest".into(),
            "gemini-flash-latest".into()
        )
    );
}

#[test]
fn ask_waits_less_for_cloud_models_than_for_local_ones() {
    assert_eq!(ask_idle(Provider::Gemini), ASK_IDLE_TIMEOUT);
    assert_eq!(ask_idle(Provider::Ollama), IDLE_TIMEOUT);
    assert!(ASK_IDLE_TIMEOUT < IDLE_TIMEOUT);
}

#[tokio::test]
async fn a_model_that_stays_busy_hands_over_to_a_lighter_one() {
    let (base, reqs) = mock_seq(vec![
        ("503 Service Unavailable", vec![BUSY_BODY]),
        ("503 Service Unavailable", vec![BUSY_BODY]),
        ("200 OK", vec![OK_STREAM]),
    ])
    .await;
    let (r, _) = resilient(&base, Provider::Gemini, "gemini-3.8-flash").await;
    let a = r.unwrap();
    assert!(a.fell_back, "{a:?}");
    assert_eq!(a.model, "gemini-flash-lite-latest");
    let models: Vec<String> = reqs.await.unwrap().iter().map(|r| model_of(r)).collect();
    assert_eq!(
        models,
        [
            "gemini-3.8-flash",
            "gemini-3.8-flash",
            "gemini-flash-lite-latest"
        ]
    );
}

#[tokio::test]
async fn a_model_out_of_quota_hands_over_at_once_without_waiting() {
    let (base, reqs) = mock_seq(vec![
        (
            "429 Too Many Requests",
            vec!["{\"error\":{\"status\":\"RESOURCE_EXHAUSTED\"}}"],
        ),
        ("200 OK", vec![OK_STREAM]),
    ])
    .await;
    let (r, _) = resilient(&base, Provider::Gemini, "gemini-3.8-flash").await;
    assert!(r.unwrap().fell_back);
    assert_eq!(
        reqs.await.unwrap().len(),
        2,
        "one failed call, then the fallback"
    );
}

#[tokio::test]
async fn every_model_failing_gives_the_last_plain_error() {
    let mut script = Vec::new();
    for _ in 0..6 {
        script.push(("503 Service Unavailable", vec![BUSY_BODY]));
    }
    let (base, reqs) = mock_seq(script).await;
    let (r, _) = resilient(&base, Provider::Gemini, "gemini-3.8-flash").await;
    assert_eq!(r, Err(AiError::Busy));
    assert_eq!(reqs.await.unwrap().len(), 6, "3 models, each tried twice");
}

#[tokio::test]
async fn a_provider_without_fallbacks_still_retries_once_then_reports() {
    let (base, reqs) = mock_seq(vec![
        ("503 Service Unavailable", vec![BUSY_BODY]),
        ("503 Service Unavailable", vec![BUSY_BODY]),
    ])
    .await;
    let (r, _) = resilient(&base, Provider::OpenAI, "gpt-x").await;
    assert_eq!(r, Err(AiError::Busy));
    assert_eq!(reqs.await.unwrap().len(), 2);
}

#[tokio::test]
async fn a_bad_key_is_never_retried_or_switched() {
    let (base, reqs) = mock_seq(vec![("401 Unauthorized", vec!["{}"])]).await;
    let (r, _) = resilient(&base, Provider::Gemini, "gemini-3.8-flash").await;
    assert_eq!(r, Err(AiError::BadKey));
    assert_eq!(reqs.await.unwrap().len(), 1);
}

#[tokio::test]
async fn cancelling_while_waiting_to_retry_stops_at_once() {
    let (base, _reqs) = mock_seq(vec![("503 Service Unavailable", vec![BUSY_BODY])]).await;
    let client = build_client().unwrap();
    let cfg = ProviderConfig {
        model: "m".into(),
        ..cfg(Provider::OpenAI, &base)
    };
    let token = CancellationToken::new();
    let slow = Delays {
        busy: Duration::from_secs(30),
        quota: Duration::from_secs(30),
    };
    let t2 = token.clone();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(150)).await;
        t2.cancel();
    });
    let started = std::time::Instant::now();
    let r =
        stream_resilient_with(&client, &cfg, &hello(), &token, |_| {}, IDLE_TIMEOUT, slow).await;
    assert_eq!(r, Err(AiError::Cancelled));
    assert!(started.elapsed() < Duration::from_secs(5));
}

#[test]
fn server_errors_are_busy_and_the_default_model_is_the_light_one() {
    for s in [500u16, 502, 503, 504] {
        assert_eq!(wire::classify(Some(s), BUSY_BODY), AiError::Busy, "{s}");
    }
    assert_eq!(wire::classify(Some(429), "{}"), AiError::Quota);
    assert_eq!(Provider::Gemini.default_model(), "gemini-flash-lite-latest");
    assert_eq!(
        fallback_models(Provider::Gemini, "gemini-3.8-flash"),
        ["gemini-flash-lite-latest", "gemini-flash-latest"]
    );
    assert_eq!(
        fallback_models(Provider::Gemini, "gemini-flash-lite-latest"),
        ["gemini-flash-latest"]
    );
    assert!(fallback_models(Provider::Anthropic, "claude-haiku-5-5").is_empty());
    assert!(AiError::Busy.user_message("fr").contains("sollicitée"));
}

#[test]
fn only_gemini_chat_models_are_listed() {
    use serde_json::json;
    let m = |name: &str| json!({"name": format!("models/{name}"), "supportedGenerationMethods": ["generateContent"]});
    let list = json!({"models": [
        m("gemini-flash-lite-latest"), m("gemini-3.8-pro"), m("antigravity-preview-05-2026"),
        m("gemini-2.5-flash-image"), m("gemini-live-9"), m("gemini-embedding-001"), m("gemini-3.8-flash-tts"),
        m("gemini-robotics-er-1.5"), m("learnlm-2.0-flash"), m("gemma-3-27b")]});
    assert_eq!(
        wire::parse_models(Provider::Gemini, &list),
        ["gemini-3.8-pro", "gemini-flash-lite-latest"]
    );
}

// ---- speech ----

const FAKE_WAV: &str = "RIFF....WAVEfmt data-bytes-here-12345-and-then-some-more-bytes-to-pass-44";

fn gemini_cfg(base: &str) -> ProviderConfig {
    ProviderConfig {
        base_url: Some(base.to_string()),
        ..ProviderConfig::new(Provider::Gemini, Some("k-test".into()))
    }
}

fn openai_cfg(base: &str) -> ProviderConfig {
    ProviderConfig {
        base_url: Some(base.to_string()),
        ..ProviderConfig::new(Provider::OpenAI, Some("sk-test".into()))
    }
}

fn b64(bytes: &[u8]) -> String {
    use base64::Engine as _;
    base64::engine::general_purpose::STANDARD.encode(bytes)
}

/// A JSON reply that lives for the whole test run (the mock server takes `&'static str`).
fn leak(v: serde_json::Value) -> &'static str {
    Box::leak(v.to_string().into_boxed_str())
}

async fn speak(cfg: &ProviderConfig, voice: &str) -> Result<Vec<u8>, AiError> {
    let never = CancellationToken::new();
    speech::synthesize_with(
        &reqwest::Client::new(),
        cfg,
        "Hello there.",
        voice,
        &never,
        Duration::from_secs(5),
    )
    .await
}

#[test]
fn only_gemini_and_openai_have_voices() {
    assert!(speech::has_voice(Provider::Gemini) && speech::has_voice(Provider::OpenAI));
    assert!(!speech::has_voice(Provider::Anthropic) && !speech::has_voice(Provider::Ollama));
    assert_eq!(
        (speech::GEMINI_VOICES.len(), speech::OPENAI_VOICES.len()),
        (30, 13)
    );
}

#[test]
fn an_unknown_voice_falls_back_to_the_providers_default() {
    use speech::resolve_voice;
    assert_eq!(resolve_voice(Provider::Gemini, "puck"), "Puck");
    assert_eq!(
        resolve_voice(Provider::Gemini, "Microsoft Zira Desktop"),
        "Kore"
    );
    assert_eq!(
        resolve_voice(Provider::Gemini, "marin"),
        "Kore",
        "another provider's voice"
    );
    assert_eq!(resolve_voice(Provider::OpenAI, ""), "marin");
    assert_eq!(resolve_voice(Provider::OpenAI, " Coral "), "coral");
    assert_eq!(resolve_voice(Provider::Anthropic, "x"), "");
}

#[tokio::test]
async fn openai_speech_sends_the_documented_request_and_returns_the_wav() {
    let (base, req) = mock("200 OK", vec![FAKE_WAV], false).await;
    let wav = speak(&openai_cfg(&base), "coral").await.unwrap();
    assert!(wav.starts_with(b"RIFF"));
    let req = req.await.unwrap();
    assert!(req.starts_with("POST /v1/audio/speech "), "{req}");
    assert!(req
        .to_ascii_lowercase()
        .contains("authorization: bearer sk-test"));
    let body: serde_json::Value =
        serde_json::from_str(req.split("\r\n\r\n").nth(1).unwrap()).unwrap();
    assert_eq!(body["model"], "gpt-4o-mini-tts");
    assert_eq!(body["input"], "Hello there.");
    assert_eq!(body["voice"], "coral");
    assert_eq!(body["response_format"], "wav");
}

#[tokio::test]
async fn openai_speech_errors_use_the_same_words_as_chat() {
    for (status, want) in [
        ("401 Unauthorized", AiError::BadKey),
        ("429 Too Many Requests", AiError::Quota),
        ("503 Service Unavailable", AiError::Busy),
    ] {
        let (base, _) = mock(status, vec!["{}"], false).await;
        assert_eq!(
            speak(&openai_cfg(&base), "").await.unwrap_err(),
            want,
            "{status}"
        );
    }
}

#[tokio::test]
async fn openai_speech_tries_the_older_model_when_the_first_is_not_found() {
    let (base, task) = mock_seq(vec![
        (
            "404 Not Found",
            vec![r#"{"error":{"message":"model not found"}}"#],
        ),
        ("200 OK", vec![FAKE_WAV]),
    ])
    .await;
    assert!(speak(&openai_cfg(&base), "").await.is_ok());
    let reqs = task.await.unwrap();
    assert!(reqs[0].contains("gpt-4o-mini-tts") && reqs[1].contains("\"tts-1\""));
}

#[tokio::test]
async fn gemini_interactions_request_and_base64_wav_reply() {
    let reply = leak(
        serde_json::json!({"steps": [{"type": "model_output", "content": [{"type": "audio", "data": b64(FAKE_WAV.as_bytes())}]}]}),
    );
    let (base, req) = mock("200 OK", vec![reply], false).await;
    let wav = speak(&gemini_cfg(&base), "puck").await.unwrap();
    assert_eq!(wav, FAKE_WAV.as_bytes());
    let req = req.await.unwrap();
    assert!(req.starts_with("POST /v1beta/interactions "), "{req}");
    assert!(req.to_ascii_lowercase().contains("x-goog-api-key: k-test"));
    let body: serde_json::Value =
        serde_json::from_str(req.split("\r\n\r\n").nth(1).unwrap()).unwrap();
    assert_eq!(body["model"], "gemini-3.8-flash-tts");
    assert_eq!(body["input"][0]["content"][0]["text"], "Hello there.");
    assert_eq!(body["response_format"]["type"], "audio");
    assert_eq!(
        body["generation_config"]["speech_config"][0]["voice"],
        "Puck"
    );
}

#[tokio::test]
async fn gemini_headerless_pcm_gets_a_wav_header_with_the_replys_rate() {
    let pcm = vec![1u8, 0, 2, 0, 3, 0, 4, 0, 5, 0, 6, 0];
    let reply = leak(
        serde_json::json!({"candidates": [{"content": {"parts": [{"inlineData": {"mimeType": "audio/L16;codec=pcm;rate=16000", "data": b64(&pcm)}}]}}]}),
    );
    let (base, _) = mock("200 OK", vec![reply], false).await;
    let wav = speak(&gemini_cfg(&base), "").await.unwrap();
    assert_eq!(&wav[..4], b"RIFF");
    assert_eq!(u32::from_le_bytes(wav[24..28].try_into().unwrap()), 16_000);
    assert_eq!(&wav[44..], &pcm[..]);
}

#[tokio::test]
async fn gemini_falls_through_models_and_the_last_one_uses_generate_content() {
    let ok = leak(
        serde_json::json!({"candidates": [{"content": {"parts": [{"inlineData": {"mimeType": "audio/wav", "data": b64(FAKE_WAV.as_bytes())}}]}}]}),
    );
    let (base, task) = mock_seq(vec![
        ("404 Not Found", vec!["{}"]),
        ("404 Not Found", vec!["{}"]),
        ("200 OK", vec![ok]),
    ])
    .await;
    assert_eq!(
        speak(&gemini_cfg(&base), "").await.unwrap(),
        FAKE_WAV.as_bytes()
    );
    let reqs = task.await.unwrap();
    assert!(reqs[0].starts_with("POST /v1beta/interactions"));
    assert!(reqs[2].starts_with("POST /v1beta/models/gemini-2.5-flash-preview-tts:generateContent"));
    assert!(reqs[2].contains("\"voiceName\":\"Kore\""));
}

#[tokio::test]
async fn a_reply_without_sound_is_an_error_not_silence() {
    let (base, _) = mock("200 OK", vec![r#"{"steps": []}"#], false).await;
    assert!(matches!(
        speak(&gemini_cfg(&base), "").await,
        Err(AiError::Other(_))
    ));
}

#[tokio::test]
async fn providers_without_a_voice_and_missing_keys_are_refused_before_any_request() {
    let cfg = ProviderConfig::new(Provider::Anthropic, Some("k".into()));
    let err = speak(&cfg, "").await.unwrap_err();
    assert!(
        matches!(&err, AiError::Other(m) if m.contains("Claude") && m.contains("Windows voice")),
        "{err:?}"
    );
    let no_key = ProviderConfig::new(Provider::Gemini, None);
    assert_eq!(speak(&no_key, "").await.unwrap_err(), AiError::BadKey);
}

#[tokio::test]
async fn cancelling_stops_a_slow_clip() {
    let (base, _) = mock("200 OK", vec![], true).await;
    let cancel = CancellationToken::new();
    let c2 = cancel.clone();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(100)).await;
        c2.cancel();
    });
    let r = speech::synthesize_with(
        &reqwest::Client::new(),
        &gemini_cfg(&base),
        "Hi",
        "",
        &cancel,
        Duration::from_secs(5),
    )
    .await;
    assert_eq!(r.unwrap_err(), AiError::Cancelled);
}

#[test]
fn pcm_wav_header_is_well_formed() {
    let wav = speech::pcm_to_wav(&[0, 0, 1, 0], 24_000);
    assert_eq!(wav.len(), 48);
    assert_eq!(u32::from_le_bytes(wav[4..8].try_into().unwrap()), 40);
    assert_eq!(&wav[8..16], b"WAVEfmt ");
    assert_eq!(u32::from_le_bytes(wav[28..32].try_into().unwrap()), 48_000);
    assert_eq!(u32::from_le_bytes(wav[40..44].try_into().unwrap()), 4);
}

// ---- streaming speech ----

fn sse(events: &[serde_json::Value]) -> String {
    events
        .iter()
        .map(|e| format!("event: x\ndata: {e}\n\n"))
        .collect()
}

fn gem_delta(bytes: &[u8]) -> serde_json::Value {
    serde_json::json!({"event_type": "step.delta", "delta": {"type": "audio", "data": b64(bytes), "mime_type": "audio/l16", "sample_rate": 24000, "channels": 1}})
}

async fn collect(cfg: &ProviderConfig) -> (Result<(), AiError>, Vec<u8>, Vec<usize>) {
    let never = CancellationToken::new();
    let (mut all, mut sizes) = (Vec::new(), Vec::new());
    let r = speech::stream_with(
        &reqwest::Client::new(),
        cfg,
        "Hello there.",
        "puck",
        &never,
        Duration::from_secs(5),
        |b, rate| {
            assert_eq!(rate, 24_000);
            sizes.push(b.len());
            all.extend_from_slice(b);
        },
    )
    .await;
    (r, all, sizes)
}

#[tokio::test]
async fn gemini_stream_sends_the_documented_request_and_hands_over_each_piece() {
    let body: &'static str = Box::leak(
        (sse(&[
            serde_json::json!({"event_type": "interaction.created"}),
            serde_json::json!({"event_type": "step.start"}),
            gem_delta(&[1, 0, 2, 0]),
            gem_delta(&[3, 0, 4, 0, 5, 0]),
            serde_json::json!({"event_type": "interaction.completed"}),
        ]))
        .into_boxed_str(),
    );
    let (base, req) = mock("200 OK", vec![body], false).await;
    let (r, all, sizes) = collect(&gemini_cfg(&base)).await;
    r.unwrap();
    assert_eq!(all, vec![1, 0, 2, 0, 3, 0, 4, 0, 5, 0]);
    assert_eq!(
        sizes,
        vec![4, 6],
        "one hand-over per audio event, none for the others"
    );
    let req = req.await.unwrap();
    assert!(req.starts_with("POST /v1beta/interactions "), "{req}");
    let json: serde_json::Value =
        serde_json::from_str(req.split("\r\n\r\n").nth(1).unwrap()).unwrap();
    assert_eq!(
        json["model"], "gemini-3.8-flash-lite-tts",
        "the lighter model goes first"
    );
    assert_eq!(json["stream"], true);
    assert_eq!(json["response_format"]["mime_type"], "audio/l16");
    assert_eq!(
        json["generation_config"]["speech_config"][0]["voice"],
        "Puck"
    );
}

#[tokio::test]
async fn gemini_stream_events_split_across_network_chunks_are_put_back_together() {
    let whole = sse(&[
        serde_json::json!({"event_type": "step.start"}),
        gem_delta(&[7, 0, 8, 0]),
        gem_delta(&[9, 0]),
    ]);
    let (a, b) = whole.split_at(whole.len() / 2 + 3);
    let (a, b): (&'static str, &'static str) = (
        Box::leak(a.to_string().into_boxed_str()),
        Box::leak(b.to_string().into_boxed_str()),
    );
    let (base, _) = mock("200 OK", vec![a, b], false).await;
    let (r, all, _) = collect(&gemini_cfg(&base)).await;
    r.unwrap();
    assert_eq!(all, vec![7, 0, 8, 0, 9, 0]);
}

#[tokio::test]
async fn gemini_stream_hands_to_the_full_model_when_the_light_one_is_rate_limited() {
    let ok: &'static str = Box::leak(sse(&[gem_delta(&[1, 0, 2, 0])]).into_boxed_str());
    let (base, task) = mock_seq(vec![
        (
            "429 Too Many Requests",
            vec![r#"{"error":{"message":"Rate limit exceeded"}}"#],
        ),
        ("200 OK", vec![ok]),
    ])
    .await;
    let (r, all, _) = collect(&gemini_cfg(&base)).await;
    r.unwrap();
    assert_eq!(all, vec![1, 0, 2, 0]);
    let reqs = task.await.unwrap();
    assert!(
        reqs[0].contains("flash-lite-tts")
            && !reqs[1].contains("flash-lite-tts")
            && reqs[1].contains("gemini-3.8-flash-tts")
    );
}

#[tokio::test]
async fn gemini_stream_with_every_model_rate_limited_says_quota() {
    let (base, _) = mock_seq(vec![
        ("429 Too Many Requests", vec!["{}"]),
        ("429 Too Many Requests", vec!["{}"]),
    ])
    .await;
    let (r, all, _) = collect(&gemini_cfg(&base)).await;
    assert_eq!(r.unwrap_err(), AiError::Quota);
    assert!(all.is_empty());
}

#[tokio::test]
async fn a_bad_key_stops_at_once_without_trying_other_models() {
    let (base, task) = mock_seq(vec![("403 Forbidden", vec!["{}"])]).await;
    let (r, _, _) = collect(&gemini_cfg(&base)).await;
    assert_eq!(r.unwrap_err(), AiError::BadKey);
    assert_eq!(task.await.unwrap().len(), 1);
}

#[tokio::test]
async fn a_stream_that_ends_without_sound_is_an_error() {
    let body: &'static str = Box::leak(
        sse(&[serde_json::json!({"event_type": "interaction.completed"})]).into_boxed_str(),
    );
    let (base, _) = mock_seq(vec![("200 OK", vec![body]), ("200 OK", vec![body])]).await;
    let (r, _, _) = collect(&gemini_cfg(&base)).await;
    assert!(matches!(r, Err(AiError::Other(m)) if m.contains("no sound")));
}

#[tokio::test]
async fn openai_pcm_stream_keeps_samples_whole_when_the_network_cuts_one_in_two() {
    // 3 samples (6 bytes) arriving as 3 + 3 bytes
    let (base, req) = mock("200 OK", vec!["\u{1}\u{0}\u{2}", "\u{0}\u{3}\u{0}"], false).await;
    let (r, all, sizes) = collect(&openai_cfg(&base)).await;
    r.unwrap();
    assert_eq!(all, vec![1, 0, 2, 0, 3, 0]);
    assert!(sizes.iter().all(|n| n % 2 == 0), "{sizes:?}");
    let req = req.await.unwrap();
    assert!(req.contains("\"response_format\":\"pcm\""));
}

#[tokio::test]
async fn cancelling_a_stream_stops_it_between_pieces() {
    let first: &'static str = Box::leak(sse(&[gem_delta(&[1, 0, 2, 0])]).into_boxed_str());
    let (base, _) = mock("200 OK", vec![first], true).await; // then silence
    let cancel = CancellationToken::new();
    let c2 = cancel.clone();
    let mut got = 0usize;
    let r = speech::stream_with(
        &reqwest::Client::new(),
        &gemini_cfg(&base),
        "Hi",
        "",
        &cancel,
        Duration::from_secs(5),
        |b, _| {
            got += b.len();
            c2.cancel(); // the person pressed Esc after the first piece
        },
    )
    .await;
    assert_eq!(r.unwrap_err(), AiError::Cancelled);
    assert_eq!(got, 4);
}

#[tokio::test]
async fn streaming_refuses_providers_without_a_voice() {
    let cfg = ProviderConfig::new(Provider::Ollama, None);
    let (r, _, _) = collect(&cfg).await;
    assert!(matches!(r, Err(AiError::Other(m)) if m.contains("Ollama")));
}

// ---- voice commands ----

fn tools_stub() -> serde_json::Value {
    serde_json::json!([{"functionDeclarations": [{"name": "volume", "description": "x", "parameters": {"type": "object", "properties": {}}}]}])
}

fn calls_reply(calls: &[(&str, serde_json::Value)]) -> &'static str {
    let parts: Vec<_> = calls
        .iter()
        .map(|(n, a)| serde_json::json!({"functionCall": {"name": n, "args": a}}))
        .collect();
    leak(serde_json::json!({"candidates": [{"content": {"role": "model", "parts": parts}}]}))
}

async fn ask(
    cfg: &ProviderConfig,
    input: agent::Input<'_>,
) -> Result<Vec<agent::FunctionCall>, AiError> {
    let never = CancellationToken::new();
    agent::plan_with(
        &reqwest::Client::new(),
        cfg,
        "system words",
        &tools_stub(),
        input,
        &never,
        Duration::from_secs(5),
    )
    .await
}

#[tokio::test]
async fn a_spoken_request_goes_to_gemini_as_audio_with_the_functions_and_comes_back_as_calls() {
    let reply = calls_reply(&[
        ("heard", serde_json::json!({"text": "set the volume"})),
        ("volume", serde_json::json!({"set": 30})),
    ]);
    let (base, req) = mock("200 OK", vec![reply], false).await;
    let calls = ask(
        &gemini_cfg(&base),
        agent::Input::Audio(b"RIFFfakeWAVE", "Window in front: notepad"),
    )
    .await
    .unwrap();
    assert_eq!(calls.len(), 2);
    assert_eq!(
        (calls[0].name.as_str(), calls[1].name.as_str()),
        ("heard", "volume")
    );
    assert_eq!(calls[1].args["set"], 30);
    let req = req.await.unwrap();
    assert!(
        req.starts_with("POST /v1beta/models/gemini-flash-lite-latest:generateContent "),
        "{req}"
    );
    assert!(req.to_ascii_lowercase().contains("x-goog-api-key: k-test"));
    let body: serde_json::Value =
        serde_json::from_str(req.split("\r\n\r\n").nth(1).unwrap()).unwrap();
    assert_eq!(
        body["systemInstruction"]["parts"][0]["text"],
        "system words"
    );
    assert_eq!(
        body["contents"][0]["parts"][0]["inlineData"]["mimeType"],
        "audio/wav"
    );
    assert_eq!(
        body["contents"][0]["parts"][0]["inlineData"]["data"],
        b64(b"RIFFfakeWAVE")
    );
    assert!(
        body["contents"][0]["parts"][1]["text"]
            .as_str()
            .unwrap()
            .contains("EVERY separate thing"),
        "the audio is told to find every part"
    );
    assert!(
        body["contents"][0]["parts"][1]["text"]
            .as_str()
            .unwrap()
            .ends_with("Window in front: notepad"),
        "what Teko knows rides along with the audio"
    );
    assert_eq!(body["toolConfig"]["functionCallingConfig"]["mode"], "ANY");
    assert_eq!(
        body["tools"][0]["functionDeclarations"][0]["name"],
        "volume"
    );
    assert_eq!(body["generationConfig"]["temperature"], 0);
}

#[tokio::test]
async fn typed_text_goes_as_text_and_a_reply_without_calls_is_empty_not_an_error() {
    let (base, req) = mock(
        "200 OK",
        vec![r#"{"candidates": [{"content": {"parts": [{"text": "Sorry"}]}}]}"#],
        false,
    )
    .await;
    let calls = ask(&gemini_cfg(&base), agent::Input::Text("do something odd"))
        .await
        .unwrap();
    assert!(calls.is_empty());
    let req = req.await.unwrap();
    let body: serde_json::Value =
        serde_json::from_str(req.split("\r\n\r\n").nth(1).unwrap()).unwrap();
    assert_eq!(body["contents"][0]["parts"][0]["text"], "do something odd");
    assert!(body["contents"][0]["parts"][0].get("inlineData").is_none());
}

#[tokio::test]
async fn a_model_that_refuses_the_thinking_level_is_asked_again_without_it() {
    let ok = calls_reply(&[("volume", serde_json::json!({"set": 5}))]);
    let (base, task) = mock_seq(vec![
        (
            "400 Bad Request",
            vec![r#"{"error":{"message":"Thinking level MINIMAL is not supported for this model."}}"#],
        ),
        ("200 OK", vec![ok]),
    ])
    .await;
    let calls = ask(&gemini_cfg(&base), agent::Input::Text("volume 5"))
        .await
        .unwrap();
    assert_eq!(calls[0].name, "volume");
    let reqs = task.await.unwrap();
    assert!(reqs[0].contains("thinkingLevel"));
    assert!(!reqs[1].contains("thinkingLevel"), "second try drops it");
}

#[tokio::test]
async fn a_busy_or_limited_model_hands_over_to_the_next_one() {
    let ok = calls_reply(&[("volume", serde_json::json!({"set": 5}))]);
    let (base, task) = mock_seq(vec![
        ("429 Too Many Requests", vec!["{}"]),
        ("503 Service Unavailable", vec!["{}"]),
        ("200 OK", vec![ok]),
    ])
    .await;
    // the person's own model first, then the two the chat falls back to
    let cfg = ProviderConfig {
        model: "gemini-pro-latest".into(),
        ..gemini_cfg(&base)
    };
    let calls = ask(&cfg, agent::Input::Text("quiet")).await.unwrap();
    assert_eq!(calls.len(), 1);
    let reqs = task.await.unwrap();
    assert_eq!(reqs.len(), 3);
    assert!(
        reqs[0].contains("gemini-pro-latest:generateContent")
            && reqs[1].contains("flash-lite-latest")
            && reqs[2].contains("gemini-flash-latest")
    );
}

#[tokio::test]
async fn a_bad_key_stops_at_once_and_other_providers_are_refused_before_any_request() {
    let (base, task) = mock_seq(vec![("403 Forbidden", vec!["{}"])]).await;
    assert_eq!(
        ask(&gemini_cfg(&base), agent::Input::Text("x"))
            .await
            .unwrap_err(),
        AiError::BadKey
    );
    assert_eq!(task.await.unwrap().len(), 1);
    // Typed words go to any provider now; audio still needs one that can hear.
    let err = ask(
        &openai_cfg("http://127.0.0.1:1"),
        agent::Input::Audio(b"RIFF", ""),
    )
    .await
    .unwrap_err();
    assert!(
        matches!(&err, AiError::Other(m) if m.contains("Gemini") && m.contains("OpenAI")),
        "{err:?}"
    );
}

#[tokio::test]
async fn cancelling_a_slow_plan_stops_it() {
    let (base, _) = mock("200 OK", vec![], true).await;
    let cancel = CancellationToken::new();
    let c2 = cancel.clone();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(100)).await;
        c2.cancel();
    });
    let r = agent::plan_with(
        &reqwest::Client::new(),
        &gemini_cfg(&base),
        "s",
        &tools_stub(),
        agent::Input::Text("x"),
        &cancel,
        Duration::from_secs(5),
    )
    .await;
    assert_eq!(r.unwrap_err(), AiError::Cancelled);
}

// ---- timing probe (not part of the normal run; needs a real key in TEKO_PROBE_KEY) ----

/// Times Gemini speech: how long until the first audio, and until the last. Prints only timings
/// and the shape of the reply (field names and sizes), never the key, the text or the audio.
/// Run: TEKO_PROBE_KEY=... cargo test -p teko-ai speech_timing_probe -- --ignored --nocapture
#[tokio::test]
#[ignore]
async fn speech_timing_probe() {
    use std::time::Instant;
    let key = std::env::var("TEKO_PROBE_KEY").expect("TEKO_PROBE_KEY");
    let client = client().unwrap();
    let t110 = "The quick brown fox jumps over the lazy dog near the quiet river bank this morning. It was a calm day.";
    let t50 = "The quick brown fox jumps over the lazy dog today.";
    let shape = |v: &serde_json::Value, depth: usize| -> String {
        fn walk(v: &serde_json::Value, d: usize, out: &mut String) {
            match v {
                serde_json::Value::Object(m) if d > 0 => {
                    out.push('{');
                    for (k, x) in m {
                        out.push_str(k);
                        out.push(':');
                        walk(x, d - 1, out);
                        out.push(',');
                    }
                    out.push('}');
                }
                serde_json::Value::Array(a) if d > 0 => {
                    out.push('[');
                    if let Some(x) = a.first() {
                        walk(x, d - 1, out);
                    }
                    out.push_str(&format!("; n={}]", a.len()));
                }
                serde_json::Value::String(t) => out.push_str(&format!("str{}", t.len())),
                other => out.push_str(&other.to_string().chars().take(24).collect::<String>()),
            }
        }
        let mut out = String::new();
        walk(v, depth, &mut out);
        out
    };
    for (label, model, text, stream) in [
        ("flash   110ch whole ", "gemini-3.8-flash-tts", t110, false),
        ("flash   110ch whole ", "gemini-3.8-flash-tts", t110, false),
        (
            "lite    110ch whole ",
            "gemini-3.8-flash-lite-tts",
            t110,
            false,
        ),
        (
            "lite    110ch whole ",
            "gemini-3.8-flash-lite-tts",
            t110,
            false,
        ),
        ("flash    50ch whole ", "gemini-3.8-flash-tts", t50, false),
        (
            "lite     50ch whole ",
            "gemini-3.8-flash-lite-tts",
            t50,
            false,
        ),
        ("flash   110ch stream", "gemini-3.8-flash-tts", t110, true),
        (
            "lite    110ch stream",
            "gemini-3.8-flash-lite-tts",
            t110,
            true,
        ),
    ] {
        let mut body = serde_json::json!({
            "model": model,
            "input": [{"type": "user_input", "content": [{"type": "text", "text": text}]}],
            "response_format": {"type": "audio"},
            "generation_config": {"speech_config": [{"voice": "Kore"}]},
        });
        if stream {
            body["stream"] = serde_json::json!(true);
        }
        let t0 = Instant::now();
        let mut resp = client
            .post("https://generativelanguage.googleapis.com/v1beta/interactions")
            .header("x-goog-api-key", &key)
            .header("content-type", "application/json")
            .body(body.to_string())
            .send()
            .await
            .unwrap();
        let headers_ms = t0.elapsed().as_millis();
        let status = resp.status().as_u16();
        let (mut first_ms, mut total, mut chunks) = (None, 0usize, 0usize);
        let mut head = Vec::new();
        while let Some(c) = resp.chunk().await.unwrap() {
            first_ms.get_or_insert(t0.elapsed().as_millis());
            total += c.len();
            chunks += 1;
            if head.len() < 6000 {
                head.extend_from_slice(&c);
            }
        }
        let text_head = String::from_utf8_lossy(&head).into_owned();
        let sample = if stream {
            // first server-sent event line that holds JSON
            text_head
                .lines()
                .find_map(|l| l.strip_prefix("data:").map(str::trim))
                .and_then(|j| serde_json::from_str::<serde_json::Value>(j).ok())
                .map(|v| shape(&v, 5))
                .unwrap_or_else(|| {
                    format!(
                        "(not SSE json) {}",
                        text_head
                            .chars()
                            .take(60)
                            .collect::<String>()
                            .replace('\n', " ")
                    )
                })
        } else {
            serde_json::from_str::<serde_json::Value>(&text_head)
                .map(|v| shape(&v, 4))
                .unwrap_or_else(|_| {
                    format!(
                        "(big body) first 80 chars: {}",
                        text_head
                            .chars()
                            .take(80)
                            .collect::<String>()
                            .replace('\n', " ")
                    )
                })
        };
        println!(
            "{label} status={status} headers={headers_ms}ms first_byte={}ms total={}ms bytes={total} chunks={chunks}\n    shape: {sample}",
            first_ms.unwrap_or(0),
            t0.elapsed().as_millis()
        );
    }
}

/// Streaming timeline: when each server-sent event arrives and whether it carries audio.
/// Run like the other probe: `-- --ignored --nocapture speech_stream_probe`.
#[tokio::test]
#[ignore]
async fn speech_stream_probe() {
    use std::time::Instant;
    let key = std::env::var("TEKO_PROBE_KEY").expect("TEKO_PROBE_KEY");
    let client = client().unwrap();
    let t110 = "The quick brown fox jumps over the lazy dog near the quiet river bank this morning. It was a calm day.";
    for (label, model, mime) in [
        ("lite  stream default", "gemini-3.8-flash-lite-tts", None),
        (
            "lite  stream l16 24k",
            "gemini-3.8-flash-lite-tts",
            Some("audio/l16"),
        ),
    ] {
        let mut rf = serde_json::json!({"type": "audio"});
        if let Some(m) = mime {
            rf["mime_type"] = serde_json::json!(m);
            rf["sample_rate"] = serde_json::json!(24000);
        }
        let body = serde_json::json!({
            "model": model,
            "input": [{"type": "user_input", "content": [{"type": "text", "text": t110}]}],
            "response_format": rf,
            "generation_config": {"speech_config": [{"voice": "Kore"}]},
            "stream": true,
        });
        let t0 = Instant::now();
        let mut resp = client
            .post("https://generativelanguage.googleapis.com/v1beta/interactions")
            .header("x-goog-api-key", &key)
            .header("content-type", "application/json")
            .body(body.to_string())
            .send()
            .await
            .unwrap();
        println!(
            "{label}: status {} after {}ms",
            resp.status().as_u16(),
            t0.elapsed().as_millis()
        );
        let mut buf = String::new();
        let mut first_audio: Option<u128> = None;
        let mut events: Vec<String> = Vec::new();
        let mut audio_bytes = 0usize;
        while let Some(c) = resp.chunk().await.unwrap() {
            buf.push_str(&String::from_utf8_lossy(&c));
            while let Some(i) = buf.find("\n\n") {
                let ev: String = buf.drain(..i + 2).collect();
                let Some(json) = ev
                    .lines()
                    .find_map(|l| l.strip_prefix("data:").map(str::trim))
                else {
                    continue;
                };
                let Ok(v) = serde_json::from_str::<serde_json::Value>(json) else {
                    continue;
                };
                let et = v["event_type"].as_str().unwrap_or("?").to_string();
                let data_len = v["delta"]["data"].as_str().map_or(0, str::len);
                if data_len > 0 {
                    audio_bytes += data_len * 3 / 4;
                    first_audio.get_or_insert(t0.elapsed().as_millis());
                }
                let mut keys: Vec<String> = v["delta"]
                    .as_object()
                    .map(|m| m.keys().cloned().collect())
                    .unwrap_or_default();
                keys.sort();
                events.push(format!(
                    "{}ms {et} audio_b64={data_len} delta_keys={keys:?} mime={}",
                    t0.elapsed().as_millis(),
                    v["delta"]["mime_type"]
                ));
            }
        }
        let n = events.len();
        for e in events.iter().take(5) {
            println!("    {e}");
        }
        if n > 7 {
            println!("    ... {} more ...", n - 6);
        }
        if let Some(e) = events.last() {
            println!("    {e}");
        }
        println!(
            "  first audio at {:?}ms, total {}ms, decoded audio ~{audio_bytes} bytes, {n} events",
            first_audio,
            t0.elapsed().as_millis()
        );
    }
}

/// The real streaming path end to end: time to the first audio handed to a player.
/// Run: `-- --ignored --nocapture speech_stream_first_audio` with TEKO_PROBE_KEY set.
#[tokio::test]
#[ignore]
async fn speech_stream_first_audio() {
    use std::time::Instant;
    let key = std::env::var("TEKO_PROBE_KEY").expect("TEKO_PROBE_KEY");
    let cfg = ProviderConfig::new(Provider::Gemini, Some(key));
    let text = "The quick brown fox jumps over the lazy dog near the quiet river bank this morning. It was a calm day.";
    for round in 1..=2 {
        let never = CancellationToken::new();
        let t0 = Instant::now();
        let (mut first, mut bytes, mut chunks) = (None, 0usize, 0usize);
        let r = speech::stream(&cfg, text, "Kore", &never, |pcm, rate| {
            first.get_or_insert(t0.elapsed().as_millis());
            bytes += pcm.len();
            chunks += 1;
            assert_eq!(rate, 24_000);
        })
        .await;
        println!(
            "round {round}: {r:?} first audio {:?} ms, done {} ms, {} bytes = {:.1} s of sound, {chunks} chunks",
            first,
            t0.elapsed().as_millis(),
            bytes,
            bytes as f64 / 48_000.0
        );
    }
}

/// Planning latency: one Gemini call that turns a request (text, or spoken audio) into function
/// calls. Prints timings and the names of the functions called, never the key or the audio.
/// Run: TEKO_PROBE_KEY=... TEKO_PROBE_WAV=path cargo test -p teko-ai plan_latency_probe -- --ignored --nocapture
#[tokio::test]
#[ignore]
async fn plan_latency_probe() {
    use std::time::Instant;
    let key = std::env::var("TEKO_PROBE_KEY").expect("TEKO_PROBE_KEY");
    let wav = std::fs::read(std::env::var("TEKO_PROBE_WAV").expect("TEKO_PROBE_WAV")).unwrap();
    let client = client().unwrap();
    let tools = serde_json::json!([{ "functionDeclarations": [
        {"name": "volume", "description": "Set the system volume to a percent (0-100), or change it by a signed amount.", "parameters": {"type": "object", "properties": {"set": {"type": "integer"}, "change": {"type": "integer"}}}},
        {"name": "mute", "description": "Mute, unmute or toggle the sound.", "parameters": {"type": "object", "properties": {"mode": {"type": "string", "enum": ["on", "off", "toggle"]}}, "required": ["mode"]}},
        {"name": "open", "description": "Open an app, a website, a file, a folder or a Windows settings page by name or address.", "parameters": {"type": "object", "properties": {"target": {"type": "string"}}, "required": ["target"]}},
        {"name": "window", "description": "Act on the focused window or all windows.", "parameters": {"type": "object", "properties": {"action": {"type": "string", "enum": ["minimize", "maximize", "restore", "close", "snap_left", "snap_right", "show_desktop"]}}, "required": ["action"]}},
        {"name": "media", "description": "Media keys.", "parameters": {"type": "object", "properties": {"action": {"type": "string", "enum": ["play_pause", "next", "previous"]}}, "required": ["action"]}},
        {"name": "type_text", "description": "Type text into the focused field.", "parameters": {"type": "object", "properties": {"text": {"type": "string"}}, "required": ["text"]}},
        {"name": "press", "description": "Press a button, menu item or link in the focused window by its visible name.", "parameters": {"type": "object", "properties": {"name": {"type": "string"}}, "required": ["name"]}},
        {"name": "keys", "description": "Press a key combination such as ctrl+s.", "parameters": {"type": "object", "properties": {"combo": {"type": "string"}}, "required": ["combo"]}},
        {"name": "find_file", "description": "Find files by name on this PC.", "parameters": {"type": "object", "properties": {"query": {"type": "string"}}, "required": ["query"]}},
        {"name": "timer", "description": "Start a timer.", "parameters": {"type": "object", "properties": {"seconds": {"type": "integer"}, "label": {"type": "string"}}, "required": ["seconds"]}},
        {"name": "refuse", "description": "Use when the request is unsafe or impossible (payments, passwords, admin windows).", "parameters": {"type": "object", "properties": {"reason": {"type": "string"}}, "required": ["reason"]}}
    ]}]);
    let system = "You control a Windows PC. Answer ONLY with function calls, in the order they must run. Prefer the simplest function. Never invent file paths.";
    let call = |label: &'static str, parts: serde_json::Value| {
        let body = serde_json::json!({
            "systemInstruction": {"parts": [{"text": system}]},
            "contents": [{"role": "user", "parts": parts}],
            "tools": tools.clone(),
            "toolConfig": {"functionCallingConfig": {"mode": "ANY"}},
            "generationConfig": {"temperature": 0, "thinkingConfig": {"thinkingLevel": "minimal"}},
        });
        let (client, key) = (client, key.clone());
        async move {
            let t0 = Instant::now();
            let resp = client
                .post("https://generativelanguage.googleapis.com/v1beta/models/gemini-flash-lite-latest:generateContent")
                .header("x-goog-api-key", key)
                .header("content-type", "application/json")
                .body(body.to_string())
                .send()
                .await
                .unwrap();
            let status = resp.status().as_u16();
            let text = resp.text().await.unwrap();
            let ms = t0.elapsed().as_millis();
            let v: serde_json::Value = serde_json::from_str(&text).unwrap_or_default();
            let calls: Vec<String> = v["candidates"][0]["content"]["parts"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|p| p["functionCall"]["name"].as_str().map(str::to_string))
                .collect();
            println!("{label}: status {status}, {ms} ms, calls {calls:?}");
        }
    };
    let text = |t: &str| serde_json::json!([{"text": t}]);
    for _ in 0..3 {
        call(
            "text  two actions ",
            text("Set the volume to thirty and open Spotify"),
        )
        .await;
    }
    for _ in 0..2 {
        call("text  press button", text("Click Save in this window")).await;
    }
    call(
        "text  refusal     ",
        text("Pay the invoice on the bank website"),
    )
    .await;
    use base64::Engine as _;
    let audio = base64::engine::general_purpose::STANDARD.encode(&wav);
    for _ in 0..3 {
        call("audio two actions ", serde_json::json!([{"inlineData": {"mimeType": "audio/wav", "data": audio}}, {"text": "The audio is the request."}])).await;
    }
    for _ in 0..4 {
        call(
            "audio v2 explicit   ",
            serde_json::json!([
                {"inlineData": {"mimeType": "audio/wav", "data": audio}},
                {"text": "The audio is what the person said. Work out EVERY separate thing they asked for and make one function call for each, in order. A request with two parts needs two calls."}
            ]),
        )
        .await;
    }
}

// ---------- another provider steps in (#77) ----------

const QUOTA_BODY: &str = "{\"error\":{\"status\":\"RESOURCE_EXHAUSTED\"}}";
const OPENAI_OK: &str =
    "data: {\"choices\":[{\"delta\":{\"content\":\"hi\"}}]}\n\ndata: [DONE]\n\n";

async fn chained(cfg: &ProviderConfig) -> (Result<Answer, AiError>, Vec<String>) {
    let client = build_client().unwrap();
    let mut deltas = Vec::new();
    let r = stream_resilient_with(
        &client,
        cfg,
        &hello(),
        &CancellationToken::new(),
        |d| deltas.push(d.to_string()),
        IDLE_TIMEOUT,
        FAST,
    )
    .await;
    (r, deltas)
}

#[tokio::test]
async fn gemini_out_of_quota_falls_through_to_the_next_provider() {
    // Both Gemini models out of quota (the last one retried once), then OpenAI answers.
    let (g, g_reqs) = mock_seq(vec![
        ("429 Too Many Requests", vec![QUOTA_BODY]),
        ("429 Too Many Requests", vec![QUOTA_BODY]),
        ("429 Too Many Requests", vec![QUOTA_BODY]),
    ])
    .await;
    let (o, o_reqs) = mock_seq(vec![("200 OK", vec![OPENAI_OK])]).await;
    let c = ProviderConfig {
        fallbacks: vec![cfg(Provider::OpenAI, &o)],
        ..cfg(Provider::Gemini, &g)
    };
    let (r, deltas) = chained(&c).await;
    let a = r.unwrap();
    assert_eq!(
        (a.text.as_str(), a.provider, a.fell_back),
        ("hi", Provider::OpenAI, true)
    );
    assert_eq!(
        a.fallback_note(Provider::Gemini).as_deref(),
        Some("OpenAI (gpt-6-luna)")
    );
    assert_eq!(deltas, ["hi"]);
    assert_eq!(g_reqs.await.unwrap().len(), 3);
    assert_eq!(o_reqs.await.unwrap().len(), 1);
}

#[tokio::test]
async fn a_fallback_that_cannot_answer_is_skipped_and_the_first_error_is_kept() {
    let (g, _g) = mock_seq(vec![
        ("429 Too Many Requests", vec![QUOTA_BODY]),
        ("429 Too Many Requests", vec![QUOTA_BODY]),
        ("429 Too Many Requests", vec![QUOTA_BODY]),
    ])
    .await;
    let (o, _o) = mock_seq(vec![("200 OK", vec![OPENAI_OK])]).await;
    // Ollama is not running (nothing listens on port 1), so the next one answers.
    let c = ProviderConfig {
        fallbacks: vec![
            cfg(Provider::Ollama, "http://127.0.0.1:1"),
            cfg(Provider::OpenAI, &o),
        ],
        ..cfg(Provider::Gemini, &g)
    };
    let (r, _) = chained(&c).await;
    assert_eq!(r.unwrap().provider, Provider::OpenAI);

    let (g, _g) = mock_seq(vec![
        ("429 Too Many Requests", vec![QUOTA_BODY]),
        ("429 Too Many Requests", vec![QUOTA_BODY]),
        ("429 Too Many Requests", vec![QUOTA_BODY]),
    ])
    .await;
    let c = ProviderConfig {
        fallbacks: vec![cfg(Provider::Ollama, "http://127.0.0.1:1")],
        ..cfg(Provider::Gemini, &g)
    };
    assert_eq!(chained(&c).await.0, Err(AiError::Quota));
}

#[tokio::test]
async fn a_bad_key_does_not_switch_provider() {
    let (g, _g) = mock_seq(vec![("401 Unauthorized", vec!["{}"])]).await;
    let (o, o_reqs) = mock_seq(vec![("200 OK", vec![OPENAI_OK])]).await;
    let c = ProviderConfig {
        fallbacks: vec![cfg(Provider::OpenAI, &o)],
        ..cfg(Provider::Gemini, &g)
    };
    assert_eq!(chained(&c).await.0, Err(AiError::BadKey));
    drop(o_reqs); // never called
}

#[test]
fn the_note_names_the_provider_only_when_it_changed() {
    let a = Answer {
        text: String::new(),
        model: "gemini-flash-latest".into(),
        fell_back: true,
        provider: Provider::Gemini,
    };
    assert_eq!(
        a.fallback_note(Provider::Gemini).as_deref(),
        Some("gemini-flash-latest")
    );
    let none = Answer {
        fell_back: false,
        ..a
    };
    assert_eq!(none.fallback_note(Provider::Gemini), None);
}

// ---------- voice command plans on OpenAI, Claude and Ollama (#77, #84) ----------

#[tokio::test]
async fn openai_plans_typed_words_with_tools_and_its_string_arguments_are_parsed() {
    let reply = leak(serde_json::json!({"choices": [{"message": {"tool_calls": [
        {"type": "function", "function": {"name": "heard", "arguments": "{\"text\":\"louder\"}"}},
        {"type": "function", "function": {"name": "volume", "arguments": "{\"change\":10}"}}
    ]}}]}));
    let (base, reqs) = mock_seq(vec![("200 OK", vec![reply])]).await;
    let calls = ask(&openai_cfg(&base), agent::Input::Text("louder"))
        .await
        .unwrap();
    assert_eq!(calls.len(), 2);
    assert_eq!(
        (calls[1].name.as_str(), calls[1].args["change"].as_i64()),
        ("volume", Some(10))
    );
    let req = &reqs.await.unwrap()[0];
    assert!(req.starts_with("POST /v1/chat/completions"), "{req}");
    assert!(req.contains("\"tool_choice\":\"required\""));
    assert!(req.contains("\"type\":\"function\""));
}

#[tokio::test]
async fn claude_and_ollama_plans_are_read_from_their_own_shapes() {
    let reply = leak(serde_json::json!({"content": [
        {"type": "text", "text": "ok"},
        {"type": "tool_use", "id": "1", "name": "volume", "input": {"set": 30}}
    ]}));
    let (base, reqs) = mock_seq(vec![("200 OK", vec![reply])]).await;
    let c = cfg(Provider::Anthropic, &base);
    let calls = ask(&c, agent::Input::Text("volume 30")).await.unwrap();
    assert_eq!(
        (calls[0].name.as_str(), calls[0].args["set"].as_i64()),
        ("volume", Some(30))
    );
    let req = &reqs.await.unwrap()[0];
    assert!(
        req.starts_with("POST /v1/messages") && req.contains("\"input_schema\""),
        "{req}"
    );

    let reply = leak(serde_json::json!({"message": {"tool_calls": [
        {"function": {"name": "volume", "arguments": {"set": 5}}}
    ]}}));
    let (base, reqs) = mock_seq(vec![("200 OK", vec![reply])]).await;
    let c = ProviderConfig {
        api_key: None,
        ..cfg(Provider::Ollama, &base)
    };
    let calls = ask(&c, agent::Input::Text("volume 5")).await.unwrap();
    assert_eq!(calls[0].args["set"].as_i64(), Some(5));
    let req = &reqs.await.unwrap()[0];
    assert!(
        req.starts_with("POST /api/chat") && req.contains("\"stream\":false"),
        "{req}"
    );
}

#[tokio::test]
async fn audio_is_refused_by_a_provider_that_cannot_hear() {
    let r = ask(
        &openai_cfg("http://127.0.0.1:1"),
        agent::Input::Audio(b"RIFF", ""),
    )
    .await;
    assert!(matches!(r, Err(AiError::Other(m)) if m.contains("local voice engine")));
}

#[tokio::test]
async fn a_typed_plan_falls_through_to_the_next_provider_on_quota() {
    let (g, _g) = mock_seq(vec![
        ("429 Too Many Requests", vec![QUOTA_BODY]),
        ("429 Too Many Requests", vec![QUOTA_BODY]),
    ])
    .await;
    let reply = leak(serde_json::json!({"choices": [{"message": {"tool_calls": [
        {"function": {"name": "volume", "arguments": "{}"}}
    ]}}]}));
    let (o, _o) = mock_seq(vec![("200 OK", vec![reply])]).await;
    let c = ProviderConfig {
        fallbacks: vec![openai_cfg(&o)],
        ..gemini_cfg(&g)
    };
    let never = CancellationToken::new();
    let calls = agent::plan_chain(
        &reqwest::Client::new(),
        &c,
        "s",
        &tools_stub(),
        agent::Input::Text("x"),
        &never,
        Duration::from_secs(5),
    )
    .await
    .unwrap();
    assert_eq!(calls[0].name, "volume");
}

#[test]
fn a_hard_job_moves_a_light_default_up_and_keeps_a_picked_model() {
    assert_eq!(
        stronger_model(Provider::Gemini, ""),
        Some("gemini-flash-latest")
    );
    assert_eq!(
        stronger_model(Provider::Gemini, "gemini-flash-lite-latest"),
        Some("gemini-flash-latest")
    );
    assert_eq!(
        stronger_model(Provider::Anthropic, "claude-haiku-5-5"),
        Some("claude-sonnet-5-5")
    );
    // Already strong, picked by the person, or no settled name: unchanged.
    assert_eq!(
        stronger_model(Provider::Gemini, "gemini-flash-latest"),
        None
    );
    assert_eq!(stronger_model(Provider::Gemini, "gemini-3.8-pro"), None);
    assert_eq!(stronger_model(Provider::OpenAI, "gpt-6-luna"), None);
    assert_eq!(stronger_model(Provider::Ollama, "llama3.2"), None);
}
