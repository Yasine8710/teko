//! Brook helpers that need no network (#126): the file links of a page, and the SHA-256 a site
//! publishes for a file.

/// Every href of an HTML page, as written (entities `&amp;` decoded), in page order.
pub fn hrefs(html: &str) -> Vec<String> {
    let lower = html.to_ascii_lowercase();
    let mut out = Vec::new();
    let mut from = 0;
    while let Some(at) = lower[from..].find("href=") {
        let start = from + at + 5;
        from = start;
        let rest = &html[start..];
        let (quote, body) = match rest.chars().next() {
            Some(q @ ('"' | '\'')) => (Some(q), &rest[1..]),
            _ => (None, rest),
        };
        let end = match quote {
            Some(q) => body.find(q),
            None => body.find(|c: char| c.is_whitespace() || c == '>'),
        }
        .unwrap_or(body.len());
        let link = body[..end].trim().replace("&amp;", "&");
        if !link.is_empty()
            && !link.starts_with('#')
            && !link.to_ascii_lowercase().starts_with("javascript:")
        {
            out.push(link);
        }
    }
    out
}

/// The extension of a link's last path segment, lowercase ("" when none). Query and fragment
/// are ignored.
pub fn link_ext(link: &str) -> String {
    let path = link.split(['?', '#']).next().unwrap_or("");
    let last = path.rsplit('/').next().unwrap_or("");
    last.rsplit_once('.')
        .map(|(_, e)| e.to_ascii_lowercase())
        .filter(|e| !e.is_empty() && e.chars().all(|c| c.is_ascii_alphanumeric()))
        .unwrap_or_default()
}

fn hex64(token: &str) -> Option<String> {
    let t = token.trim_matches(|c: char| !c.is_ascii_hexdigit());
    (t.len() == 64 && t.chars().all(|c| c.is_ascii_hexdigit())).then(|| t.to_ascii_lowercase())
}

/// The SHA-256 `text` gives for `file_name`: a 64-hex token on a line that names the file
/// (a SHA256SUMS list or a download page), else the only 64-hex token in the text (a single
/// `.sha256` file). None when unclear.
pub fn sha256_for(text: &str, file_name: &str) -> Option<String> {
    let name = file_name.to_ascii_lowercase();
    if !name.is_empty() {
        for line in text.lines() {
            if line.to_ascii_lowercase().contains(&name) {
                if let Some(h) = line.split_whitespace().find_map(hex64) {
                    return Some(h);
                }
            }
        }
    }
    let mut all = text
        .split(|c: char| c.is_whitespace() || c == '<' || c == '>')
        .filter_map(hex64);
    match (all.next(), all.next()) {
        (Some(h), None) => Some(h),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_gives_its_links_in_order() {
        let html = r##"<a href="/files/app-1.2.zip">zip</a> <A HREF='setup.exe?x=1&amp;y=2'>exe</A>
            <a href=notes.txt>n</a> <a href="#top">top</a> <a href="javascript:void(0)">js</a>"##;
        assert_eq!(
            hrefs(html),
            ["/files/app-1.2.zip", "setup.exe?x=1&y=2", "notes.txt"]
        );
        assert_eq!(link_ext("/files/app-1.2.zip"), "zip");
        assert_eq!(link_ext("setup.EXE?x=1&y=2"), "exe");
        assert_eq!(link_ext("https://site.com/download/"), "");
        assert_eq!(link_ext("https://site.com/get?file=a.iso"), "");
    }

    #[test]
    fn a_published_checksum_is_found_for_its_file() {
        let a = "a".repeat(64);
        let b = "B".repeat(64);
        let sums = format!("{a}  ubuntu.iso\n{b} *other.iso\n");
        assert_eq!(sha256_for(&sums, "ubuntu.iso"), Some(a.clone()));
        assert_eq!(sha256_for(&sums, "other.iso"), Some("b".repeat(64)));
        assert_eq!(
            sha256_for(&sums, "missing.iso"),
            None,
            "two hashes, none named"
        );
        assert_eq!(sha256_for(&format!("{a}\n"), "x.zip"), Some(a.clone()));
        assert_eq!(
            sha256_for(&format!("<td>app.zip</td><td>SHA-256: {a}</td>"), "app.zip"),
            Some(a)
        );
        assert_eq!(sha256_for("no hash here", "x.zip"), None);
        assert_eq!(sha256_for(&"c".repeat(63), "x.zip"), None);
    }
}
