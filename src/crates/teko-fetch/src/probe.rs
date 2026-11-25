//! First request: what the server offers (size, ranges, validators, file name).

use crate::Error;
use reqwest::header::{
    HeaderMap, ACCEPT_ENCODING, CONTENT_DISPOSITION, CONTENT_LENGTH, CONTENT_RANGE, ETAG,
    LAST_MODIFIED, RANGE,
};
use reqwest::{Client, StatusCode};

#[derive(Clone, Debug, PartialEq)]
pub struct Probe {
    /// Address after redirects; the parts are fetched from here.
    pub url: String,
    pub size: Option<u64>,
    pub ranges: bool,
    pub etag: Option<String>,
    pub last_modified: Option<String>,
    pub name: String,
}

impl Probe {
    /// Value for `If-Range`: the strong ETag if any, else the date.
    pub fn validator(&self) -> Option<&str> {
        match &self.etag {
            Some(e) if !e.starts_with("W/") => Some(e),
            _ => self.last_modified.as_deref(),
        }
    }
}

/// Asks for byte 0 only: a 206 with a total proves range support and gives the size at once.
pub async fn probe(client: &Client, url: &str, fallback_name: &str) -> Result<Probe, Error> {
    let resp = client
        .get(url)
        .header(RANGE, "bytes=0-0")
        .header(ACCEPT_ENCODING, "identity")
        .send()
        .await?;
    let status = resp.status();
    if !status.is_success() {
        return Err(Error::Status(status.as_u16()));
    }
    let h = resp.headers();
    let (size, ranges) = if status == StatusCode::PARTIAL_CONTENT {
        match content_range_total(h) {
            Some(total) => (Some(total), true),
            None => (None, false),
        }
    } else {
        (
            h.get(CONTENT_LENGTH)
                .and_then(|v| v.to_str().ok())
                .and_then(|v| v.parse().ok()),
            false,
        )
    };
    let text = |k| h.get(k).and_then(|v| v.to_str().ok()).map(str::to_string);
    let name = file_name(h, resp.url().path(), fallback_name);
    Ok(Probe {
        url: resp.url().to_string(),
        size,
        ranges,
        etag: text(ETAG),
        last_modified: text(LAST_MODIFIED),
        name,
    })
}

fn content_range_total(h: &HeaderMap) -> Option<u64> {
    let v = h.get(CONTENT_RANGE)?.to_str().ok()?;
    v.rsplit('/').next()?.trim().parse().ok()
}

fn file_name(h: &HeaderMap, path: &str, fallback: &str) -> String {
    let from_header = h
        .get(CONTENT_DISPOSITION)
        .and_then(|v| v.to_str().ok())
        .and_then(disposition_name);
    let from_url = path
        .rsplit('/')
        .next()
        .map(percent_decode)
        .filter(|s| !s.is_empty());
    clean_name(&from_header.or(from_url).unwrap_or_default(), fallback)
}

fn disposition_name(v: &str) -> Option<String> {
    // filename*=UTF-8''name wins over filename="name"
    for part in v.split(';').map(str::trim) {
        if let Some(rest) = part.strip_prefix("filename*=") {
            if let Some((_, name)) = rest.split_once("''") {
                return Some(percent_decode(name.trim_matches('"')));
            }
        }
    }
    v.split(';')
        .map(str::trim)
        .find_map(|p| p.strip_prefix("filename="))
        .map(|n| n.trim_matches('"').to_string())
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let hex = |c: u8| (c as char).to_digit(16);
        if b[i] == b'%' && i + 2 < b.len() && hex(b[i + 1]).is_some() && hex(b[i + 2]).is_some() {
            out.push((hex(b[i + 1]).unwrap() * 16 + hex(b[i + 2]).unwrap()) as u8);
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// A file name that is safe on Windows: no path parts, no reserved characters, no trailing dots.
fn clean_name(name: &str, fallback: &str) -> String {
    let base = name.rsplit(['/', '\\']).next().unwrap_or("");
    let mut s: String = base
        .chars()
        .map(|c| {
            if "<>:\"|?*".contains(c) || c.is_control() {
                '_'
            } else {
                c
            }
        })
        .collect();
    s = s.trim().trim_end_matches('.').to_string();
    let stem = s.split('.').next().unwrap_or("").to_ascii_uppercase();
    let reserved = ["CON", "PRN", "AUX", "NUL"].contains(&stem.as_str())
        || (stem.len() == 4
            && (stem.starts_with("COM") || stem.starts_with("LPT"))
            && stem.ends_with(|c: char| c.is_ascii_digit()));
    if s.is_empty() || reserved {
        return fallback.to_string();
    }
    s.chars().take(150).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_safe() {
        assert_eq!(clean_name("..\\..\\evil.exe", "d"), "evil.exe");
        assert_eq!(clean_name("a:b?.iso", "d"), "a_b_.iso");
        assert_eq!(clean_name("con.txt", "d"), "d");
        assert_eq!(clean_name("", "d"), "d");
        assert_eq!(clean_name("file.", "d"), "file");
    }

    #[test]
    fn disposition_prefers_star_form() {
        assert_eq!(
            disposition_name("attachment; filename=\"a.zip\"").as_deref(),
            Some("a.zip")
        );
        assert_eq!(
            disposition_name("attachment; filename=\"a.zip\"; filename*=UTF-8''b%20c.zip")
                .as_deref(),
            Some("b c.zip")
        );
    }

    #[test]
    fn percent_decoding() {
        assert_eq!(percent_decode("a%20b%2"), "a b%2");
    }
}
