//! Ask reads web pages (#227): fetches one page as text, with its links, so the AI answers from
//! the page and not from memory. Public web only: no local or private-network addresses (also
//! after a redirect), no cookies, at most `MAX_BYTES` and `TIMEOUT`.
//! shortcut: hosts are checked by name and literal IP, not after DNS, so a public name that
//! resolves to a private address gets through; resolve first if pages ever come from untrusted
//! orders (today the AI picks them from the person's own order).

use base64::Engine as _;
use reqwest::{redirect, Client, Url};
use std::net::IpAddr;
use std::sync::OnceLock;
use std::time::Duration;

/// Most bytes read from one page.
pub const MAX_BYTES: usize = 2 * 1024 * 1024;
/// Longest a page read may take.
pub const TIMEOUT: Duration = Duration::from_secs(10);
/// Most characters of page text kept.
pub const MAX_TEXT: usize = 12_000;

/// A page that was read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Page {
    /// Where it ended up, after redirects.
    pub url: String,
    pub text: String,
}

/// Whether `url` may be read: http or https, a host that is not this PC or the local network.
pub fn allowed(url: &str) -> Result<Url, String> {
    check(url, false)
}

fn check(url: &str, local_ok: bool) -> Result<Url, String> {
    let u = Url::parse(url.trim()).map_err(|_| "not a web address".to_string())?;
    if !matches!(u.scheme(), "https" | "http") {
        return Err("only http and https pages".into());
    }
    let host = u
        .host_str()
        .unwrap_or_default()
        .trim_end_matches('.')
        .to_lowercase();
    if host.is_empty() {
        return Err("no host".into());
    }
    // Tests only: their local server, and nothing else of this PC or the network.
    if local_ok && host == "127.0.0.1" {
        return Ok(u);
    }
    let ip = host
        .trim_start_matches('[')
        .trim_end_matches(']')
        .parse::<IpAddr>()
        .ok();
    let private = match ip {
        Some(IpAddr::V4(v)) => {
            v.is_loopback()
                || v.is_private()
                || v.is_link_local()
                || v.is_unspecified()
                || v.is_broadcast()
                || v.octets()[0] == 100 && (64..128).contains(&v.octets()[1])
        }
        Some(IpAddr::V6(v)) => {
            v.is_loopback()
                || v.is_unspecified()
                || (v.segments()[0] & 0xfe00) == 0xfc00
                || (v.segments()[0] & 0xffc0) == 0xfe80
                || v.to_ipv4_mapped().is_some()
        }
        None => {
            !host.contains('.')
                || ["localhost", "local", "internal", "lan", "home", "corp"]
                    .iter()
                    .any(|t| host == *t || host.ends_with(&format!(".{t}")))
        }
    };
    if private {
        return Err("pages on this PC or the local network are not read".into());
    }
    Ok(u)
}

/// Bing wraps its result links (bing.com/ck/a?...&u=a1<base64>): the real address inside.
pub fn unwrap_link(href: &str) -> String {
    let Ok(u) = Url::parse(href) else {
        return href.to_string();
    };
    if !u.host_str().is_some_and(|h| h.ends_with("bing.com")) || !u.path().starts_with("/ck/") {
        return href.to_string();
    }
    u.query_pairs()
        .find(|(k, _)| k == "u")
        .and_then(|(_, v)| v.strip_prefix("a1").map(str::to_string))
        .and_then(|b| {
            base64::engine::general_purpose::URL_SAFE_NO_PAD
                .decode(b.trim_end_matches('='))
                .ok()
        })
        .and_then(|b| String::from_utf8(b).ok())
        .filter(|s| s.starts_with("http"))
        .unwrap_or_else(|| href.to_string())
}

/// The readable text of `html`: no scripts, styles or markup; block elements on their own
/// lines; each link as "text (address)", relative ones resolved against `base`; at most `max`
/// characters.
pub fn page_text(html: &str, base: Option<&Url>, max: usize) -> String {
    const SKIP: [&str; 6] = ["script", "style", "noscript", "svg", "template", "iframe"];
    const BLOCK: [&str; 20] = [
        "p",
        "div",
        "br",
        "li",
        "ul",
        "ol",
        "tr",
        "table",
        "h1",
        "h2",
        "h3",
        "h4",
        "h5",
        "h6",
        "section",
        "article",
        "header",
        "footer",
        "title",
        "blockquote",
    ];
    let mut out = String::new();
    let mut href: Option<String> = None;
    let mut rest = html;
    while let Some(lt) = rest.find('<') {
        out.push_str(&decode(&rest[..lt]));
        rest = &rest[lt..];
        if rest.starts_with("<!--") {
            rest = rest.find("-->").map_or("", |e| &rest[e + 3..]);
            continue;
        }
        let Some(gt) = rest.find('>') else { break };
        let tag = &rest[1..gt];
        rest = &rest[gt + 1..];
        let closing = tag.starts_with('/');
        let name: String = tag
            .trim_start_matches('/')
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric())
            .collect::<String>()
            .to_lowercase();
        if !closing && SKIP.contains(&name.as_str()) {
            let end = format!("</{name}");
            let lower = rest.to_ascii_lowercase();
            rest = lower.find(&end).map_or("", |i| {
                let r = &rest[i..];
                r.find('>').map_or("", |g| &r[g + 1..])
            });
            continue;
        }
        if name == "a" {
            if closing {
                if let Some(h) = href.take() {
                    out.push_str(&format!(" ({h}) "));
                }
            } else {
                href = attr(tag, "href")
                    .map(|h| decode(&h))
                    .and_then(|h| match base {
                        Some(b) => b.join(&h).ok().map(|u| u.to_string()),
                        None => Url::parse(&h).ok().map(|u| u.to_string()),
                    })
                    .filter(|h| h.starts_with("http"))
                    .map(|h| unwrap_link(&h));
            }
            continue;
        }
        if BLOCK.contains(&name.as_str()) {
            out.push('\n');
        }
    }
    out.push_str(&decode(rest));
    let mut text = String::new();
    for line in out.lines() {
        let line = line.split_whitespace().collect::<Vec<_>>().join(" ");
        if !line.is_empty() {
            text.push_str(&line);
            text.push('\n');
        }
    }
    text.chars().take(max).collect()
}

fn attr(tag: &str, key: &str) -> Option<String> {
    let lower = tag.to_ascii_lowercase();
    let mut from = 0;
    while let Some(i) = lower[from..].find(key).map(|i| from + i) {
        from = i + key.len();
        let before_ok = i == 0 || lower.as_bytes()[i - 1].is_ascii_whitespace();
        let after = lower[from..].trim_start();
        if !before_ok || !after.starts_with('=') {
            continue;
        }
        let v = tag[tag.len() - after.len() + 1..].trim_start();
        let (q, body) = match v.chars().next()? {
            c @ ('"' | '\'') => (Some(c), &v[1..]),
            _ => (None, v),
        };
        let end = match q {
            Some(c) => body.find(c)?,
            None => body
                .find(|c: char| c.is_ascii_whitespace())
                .unwrap_or(body.len()),
        };
        return Some(body[..end].to_string());
    }
    None
}

fn decode(s: &str) -> String {
    if !s.contains('&') {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        // Bytes, not str: "&é…" cut at 12 bytes may split a character (panicked live, #230).
        let Some(semi) = rest.as_bytes()[..rest.len().min(12)]
            .iter()
            .position(|&b| b == b';')
        else {
            out.push('&');
            rest = &rest[1..];
            continue;
        };
        let ent = &rest[1..semi];
        let ch = match ent {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" | "#39" => Some('\''),
            "nbsp" => Some(' '),
            _ => ent
                .strip_prefix("#x")
                .or_else(|| ent.strip_prefix("#X"))
                .and_then(|h| u32::from_str_radix(h, 16).ok())
                .or_else(|| ent.strip_prefix('#').and_then(|d| d.parse().ok()))
                .and_then(char::from_u32),
        };
        match ch {
            Some(c) => {
                out.push(c);
                rest = &rest[semi + 1..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// Reads the page at `url` as text.
pub async fn fetch(url: &str) -> Result<Page, String> {
    fetch_with(url, false).await
}

fn web_client(local_ok: bool) -> Result<Client, String> {
    let _ = rustls::crypto::ring::default_provider().install_default();
    Client::builder()
        .redirect(redirect::Policy::custom(move |a| {
            if a.previous().len() >= 5 || check(a.url().as_str(), local_ok).is_err() {
                a.stop()
            } else {
                a.follow()
            }
        }))
        .timeout(TIMEOUT)
        // An honest name: sites like Wikipedia refuse a made-up browser one (429).
        .user_agent(concat!(
            "Teko/",
            env!("CARGO_PKG_VERSION"),
            " (Windows desktop assistant; +https://github.com/Yasine8710/teko)"
        ))
        .build()
        .map_err(|e| e.to_string())
}

async fn fetch_with(url: &str, local_ok: bool) -> Result<Page, String> {
    static CLIENT: OnceLock<Result<Client, String>> = OnceLock::new();
    let u = check(url, local_ok)?;
    let client = if local_ok {
        web_client(true)?
    } else {
        CLIENT.get_or_init(|| web_client(false)).clone()?
    };
    let mut resp = client
        .get(u)
        .header("Accept", "text/html,text/plain;q=0.9")
        .header("Accept-Language", "en;q=0.9,*;q=0.5")
        .send()
        .await
        .map_err(|e| {
            if e.is_timeout() {
                "the page took too long".to_string()
            } else {
                "the page could not be reached".to_string()
            }
        })?;
    let at = resp.url().clone();
    if resp.status().is_redirection() {
        return Err("the page sends elsewhere (not followed)".into());
    }
    if !resp.status().is_success() {
        return Err(format!("the page answered {}", resp.status().as_u16()));
    }
    let kind = resp
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("text/html")
        .to_lowercase();
    if !(kind.starts_with("text/html") || kind.starts_with("text/plain") || kind.contains("xhtml"))
    {
        return Err("not a web page (a file or picture)".into());
    }
    let mut body: Vec<u8> = Vec::new();
    while let Some(chunk) = resp
        .chunk()
        .await
        .map_err(|_| "the page broke off".to_string())?
    {
        body.extend_from_slice(&chunk);
        if body.len() >= MAX_BYTES {
            body.truncate(MAX_BYTES);
            break;
        }
    }
    let raw = String::from_utf8_lossy(&body);
    let text = if kind.starts_with("text/plain") {
        raw.chars().take(MAX_TEXT).collect()
    } else {
        page_text(&raw, Some(&at), MAX_TEXT)
    };
    Ok(Page {
        url: at.to_string(),
        text,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    /// Serves `responses` (head, body) in order, one per connection.
    async fn serve(responses: Vec<(String, String)>) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move {
            for (head, body) in responses {
                let (mut sock, _) = listener.accept().await.unwrap();
                let mut buf = [0u8; 4096];
                let _ = sock.read(&mut buf).await;
                let msg = format!(
                    "HTTP/1.1 {head}\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = sock.write_all(msg.as_bytes()).await;
            }
        });
        addr
    }

    #[test]
    fn an_ampersand_before_accented_text_never_splits_a_character() {
        assert_eq!(
            decode("Lima & Perú: 10 millones"),
            "Lima & Perú: 10 millones"
        );
        assert_eq!(decode("&éééééé;x"), "&éééééé;x");
        assert_eq!(decode("a &amp; ñ &#233;"), "a & ñ é");
    }

    #[test]
    fn only_public_web_pages_may_be_read() {
        assert!(allowed("https://www.bbc.com/news").is_ok());
        assert!(allowed("http://example.com").is_ok());
        for bad in [
            "file:///C:/Windows/win.ini",
            "ftp://example.com",
            "http://localhost:8080",
            "http://127.0.0.1",
            "https://192.168.1.1/admin",
            "http://10.0.0.5",
            "http://169.254.169.254/latest",
            "http://[::1]/",
            "http://router",
            "http://printer.local",
            "not a url",
        ] {
            assert!(allowed(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn html_becomes_text_with_its_links_and_bing_links_are_unwrapped() {
        let base = Url::parse("https://news.example.com/a/b").unwrap();
        let html = r#"<html><head><title>Weather &amp; more</title><style>p{color:red}</style>
            <script>var x = "<p>no</p>";</script></head><body><!-- hidden -->
            <h1>Tunis today</h1><p>Sunny,&nbsp;24&#176;C &lt;nice&gt;</p>
            <a href="/forecast?d=2">Tomorrow</a>
            <a class=r href='https://www.bing.com/ck/a?!&amp;p=1&amp;u=a1aHR0cHM6Ly93ZWF0aGVyLmNvbS90bi9jaXR5L3R1bmlzL3RvZGF5&amp;ntb=1'>weather.com</a>
            <a href="javascript:void(0)">x</a></body></html>"#;
        let t = page_text(html, Some(&base), 5000);
        assert!(t.contains("Weather & more"), "{t}");
        assert!(t.contains("Tunis today\n"), "{t}");
        assert!(t.contains("Sunny, 24°C <nice>"), "{t}");
        assert!(
            t.contains("Tomorrow (https://news.example.com/forecast?d=2)"),
            "{t}"
        );
        assert!(
            t.contains("weather.com (https://weather.com/tn/city/tunis/today)"),
            "{t}"
        );
        assert!(
            !t.contains("color:red") && !t.contains("no</p>") && !t.contains("hidden"),
            "{t}"
        );
        assert!(!t.contains("javascript"), "{t}");
        assert_eq!(
            page_text(&"<p>abc</p>".repeat(100), None, 10)
                .chars()
                .count(),
            10
        );
    }

    #[tokio::test]
    async fn a_page_is_read_and_files_errors_and_private_redirects_are_not() {
        let page = serve(vec![(
            "200 OK\r\ncontent-type: text/html; charset=utf-8".into(),
            "<title>Hi</title><p>Hello <a href=\"/x\">there</a></p>".into(),
        )])
        .await;
        let p = fetch_with(&page, true).await.unwrap();
        assert!(
            p.text.contains("Hello there (http://127.0.0.1"),
            "{}",
            p.text
        );

        let pdf = serve(vec![(
            "200 OK\r\ncontent-type: application/pdf".into(),
            "%PDF".into(),
        )])
        .await;
        assert!(fetch_with(&pdf, true)
            .await
            .unwrap_err()
            .contains("not a web page"));

        let gone = serve(vec![(
            "404 Not Found\r\ncontent-type: text/html".into(),
            "no".into(),
        )])
        .await;
        assert!(fetch_with(&gone, true).await.unwrap_err().contains("404"));

        // The public client never reads this PC, even when a page redirects there.
        assert!(fetch(&page).await.is_err());
        let redirect = serve(vec![(
            "302 Found\r\nlocation: http://192.168.1.1/".into(),
            String::new(),
        )])
        .await;
        assert!(fetch_with(&redirect, true)
            .await
            .unwrap_err()
            .contains("sends elsewhere"));
    }

    /// Live: `cargo test -p teko-ai --lib web_live -- --ignored --nocapture` (real network).
    #[tokio::test]
    #[ignore]
    async fn web_live() {
        let t = std::time::Instant::now();
        let s = fetch("https://www.bing.com/search?q=population+of+lima+peru&setlang=en")
            .await
            .unwrap();
        let links = s.text.matches("(https://").count();
        let outside = s
            .text
            .split("(https://")
            .skip(1)
            .filter(|l| !l.starts_with("www.bing.com") && !l.contains("microsoft"))
            .count();
        eprintln!(
            "bing: {} chars, {links} links, {outside} off-bing, {} ms",
            s.text.len(),
            t.elapsed().as_millis()
        );
        assert!(outside >= 3, "{}", &s.text[..s.text.len().min(3000)]);
        let w = fetch("https://en.wikipedia.org/wiki/Lima").await.unwrap();
        eprintln!(
            "wiki: {} chars, has Peru {}",
            w.text.len(),
            w.text.contains("Peru")
        );
        assert!(w.text.contains("Peru"));
    }
}
