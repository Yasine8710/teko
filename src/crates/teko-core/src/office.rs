//! The text inside Word, PowerPoint and Excel files, for the chat. These files are zip archives
//! of XML; only the words a person sees are kept (no styles, pictures or formulas).
//! Also a base64 decoder for the bytes the chat window sends.

use std::io::{Cursor, Read};

/// Longest text handed to the AI from one file.
pub const MAX_CHARS: usize = 200_000;
/// Largest single XML part read from an archive (a guard against zip bombs).
const MAX_PART_BYTES: u64 = 60_000_000;

#[derive(Debug, PartialEq, Eq)]
pub enum OfficeError {
    /// Not docx, pptx or xlsx.
    NotOffice,
    /// Not a readable archive, or a part is missing.
    Broken,
    /// The file has no text.
    Empty,
}

/// The extensions `extract` reads.
pub fn is_office(ext: &str) -> bool {
    matches!(ext, "docx" | "pptx" | "xlsx")
}

/// The visible text of a docx, pptx or xlsx file, cut to `MAX_CHARS`.
pub fn extract(ext: &str, bytes: &[u8]) -> Result<String, OfficeError> {
    if !is_office(ext) {
        return Err(OfficeError::NotOffice);
    }
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).map_err(|_| OfficeError::Broken)?;
    let text = match ext {
        "docx" => runs(&part(&mut zip, "word/document.xml")?, "w:p", "w:t"),
        "pptx" => numbered(&mut zip, "ppt/slides/slide")?
            .iter()
            .enumerate()
            .map(|(i, xml)| format!("Slide {}\n{}", i + 1, runs(xml, "a:p", "a:t").trim()))
            .collect::<Vec<_>>()
            .join("\n\n"),
        _ => {
            let shared = part(&mut zip, "xl/sharedStrings.xml")
                .map(|x| shared_strings(&x))
                .unwrap_or_default();
            numbered(&mut zip, "xl/worksheets/sheet")?
                .iter()
                .enumerate()
                .map(|(i, xml)| format!("Sheet {}\n{}", i + 1, sheet(xml, &shared)))
                .collect::<Vec<_>>()
                .join("\n\n")
        }
    };
    let text = text.trim();
    if text.lines().all(|l| l.trim().is_empty() || is_heading(l)) {
        return Err(OfficeError::Empty);
    }
    Ok(text.chars().take(MAX_CHARS).collect())
}

fn is_heading(line: &str) -> bool {
    let l = line.trim();
    ["Slide ", "Sheet "]
        .iter()
        .any(|p| l.strip_prefix(p).is_some_and(|n| n.parse::<u32>().is_ok()))
}

fn part<R: Read + std::io::Seek>(
    zip: &mut zip::ZipArchive<R>,
    name: &str,
) -> Result<String, OfficeError> {
    let f = zip.by_name(name).map_err(|_| OfficeError::Broken)?;
    let mut s = String::new();
    f.take(MAX_PART_BYTES)
        .read_to_string(&mut s)
        .map_err(|_| OfficeError::Broken)?;
    Ok(s)
}

/// Every `<prefix>N.xml` in number order (slide2 before slide10).
fn numbered<R: Read + std::io::Seek>(
    zip: &mut zip::ZipArchive<R>,
    prefix: &str,
) -> Result<Vec<String>, OfficeError> {
    let mut names: Vec<(u32, String)> = zip
        .file_names()
        .filter_map(|n| {
            let n = n.ok()?;
            let num = n.strip_prefix(prefix)?.strip_suffix(".xml")?.parse().ok()?;
            Some((num, n.to_string()))
        })
        .collect();
    if names.is_empty() {
        return Err(OfficeError::Broken);
    }
    names.sort();
    names.iter().map(|(_, n)| part(zip, n)).collect()
}

/// Walks the tags of `xml`: text inside `<run>` elements is kept, `</para>` ends a line, tabs and
/// breaks become \t and \n.
fn runs(xml: &str, para: &str, run: &str) -> String {
    let mut out = String::new();
    let mut rest = xml;
    while let Some(lt) = rest.find('<') {
        let after = &rest[lt..];
        let Some(end) = after.find('>') else { break };
        let tag = &after[1..end];
        rest = &after[end + 1..];
        let closing = tag.starts_with('/');
        let self_closing = tag.ends_with('/');
        let name = tag
            .trim_start_matches('/')
            .split(|c: char| c.is_whitespace() || c == '/')
            .next()
            .unwrap_or("");
        if !closing && !self_closing && name == run {
            let close = format!("</{run}>");
            let stop = rest.find(&close).unwrap_or(rest.len());
            out.push_str(&unescape(&rest[..stop]));
            rest = &rest[(stop + close.len()).min(rest.len())..];
        } else if closing && name == para {
            out.push('\n');
        } else if self_closing && name.ends_with(":tab") {
            out.push('\t');
        } else if self_closing && name.ends_with(":br") {
            out.push('\n');
        }
    }
    out
}

fn shared_strings(xml: &str) -> Vec<String> {
    xml.split("</si>")
        .filter(|chunk| chunk.contains("<si"))
        .map(|chunk| runs(chunk, "", "t"))
        .collect()
}

/// A worksheet as tab-separated rows.
fn sheet(xml: &str, shared: &[String]) -> String {
    let mut rows = Vec::new();
    for row in xml.split("</row>").filter(|r| r.contains("<row")) {
        let mut cells = Vec::new();
        for cell in row.split("</c>") {
            let Some(start) = cell.rfind("<c ") else {
                continue;
            };
            let cell = &cell[start..];
            let head = &cell[..cell.find('>').unwrap_or(cell.len())];
            if head.ends_with('/') {
                continue;
            }
            let value = between(cell, "<v>", "</v>").map(unescape);
            let v = if head.contains("t=\"s\"") {
                value
                    .and_then(|i| i.trim().parse::<usize>().ok())
                    .and_then(|i| shared.get(i).cloned())
            } else if head.contains("t=\"inlineStr\"") {
                Some(runs(cell, "", "t"))
            } else {
                value
            };
            if let Some(v) = v.filter(|v| !v.is_empty()) {
                cells.push(v);
            }
        }
        if !cells.is_empty() {
            rows.push(cells.join("\t"));
        }
    }
    rows.join("\n")
}

fn between<'a>(s: &'a str, open: &str, close: &str) -> Option<&'a str> {
    let a = s.find(open)? + open.len();
    let b = s[a..].find(close)? + a;
    Some(&s[a..b])
}

fn unescape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        let tail = &rest[i..];
        let Some(semi) = tail.find(';').filter(|&n| n <= 10) else {
            out.push('&');
            rest = &tail[1..];
            continue;
        };
        let ent = &tail[1..semi];
        let ch = match ent {
            "lt" => Some('<'),
            "gt" => Some('>'),
            "amp" => Some('&'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            _ => ent
                .strip_prefix("#x")
                .and_then(|h| u32::from_str_radix(h, 16).ok())
                .or_else(|| ent.strip_prefix('#').and_then(|d| d.parse().ok()))
                .and_then(char::from_u32),
        };
        match ch {
            Some(c) => {
                out.push(c);
                rest = &tail[semi + 1..];
            }
            None => {
                out.push('&');
                rest = &tail[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// Standard base64 (padding optional). None for any other character.
pub fn decode_base64(s: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(s.len() / 4 * 3);
    let mut acc = 0u32;
    let mut bits = 0;
    for b in s.bytes().filter(|b| *b != b'=') {
        let v = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        };
        acc = acc << 6 | u32::from(v);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
            acc &= (1 << bits) - 1;
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn archive(parts: &[(&str, &str)]) -> Vec<u8> {
        let mut buf = Cursor::new(Vec::new());
        {
            let mut z = zip::ZipWriter::new(&mut buf);
            let opt = zip::write::SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Deflated);
            for (name, body) in parts {
                z.start_file(*name, opt).unwrap();
                z.write_all(body.as_bytes()).unwrap();
            }
            z.finish().unwrap();
        }
        buf.into_inner()
    }

    #[test]
    fn word_keeps_paragraphs_tabs_and_entities() {
        let doc = r#"<w:document><w:body><w:p><w:r><w:t>Hello</w:t></w:r><w:r><w:t xml:space="preserve"> world &amp; co</w:t></w:r></w:p><w:tbl/><w:p><w:r><w:t>A</w:t><w:tab/><w:t>B &#233;t&#xE9;</w:t></w:r></w:p></w:body></w:document>"#;
        let bytes = archive(&[("word/document.xml", doc)]);
        assert_eq!(
            extract("docx", &bytes).unwrap(),
            "Hello world & co\nA\tB été"
        );
    }

    #[test]
    fn powerpoint_slides_come_in_number_order() {
        let s = |t: &str| format!("<p:sld><a:p><a:r><a:t>{t}</a:t></a:r></a:p></p:sld>");
        let bytes = archive(&[
            ("ppt/slides/slide10.xml", &s("ten")),
            ("ppt/slides/slide2.xml", &s("two")),
            ("ppt/slides/_rels/slide2.xml.rels", "<x/>"),
        ]);
        assert_eq!(
            extract("pptx", &bytes).unwrap(),
            "Slide 1\ntwo\n\nSlide 2\nten"
        );
    }

    #[test]
    fn excel_reads_shared_inline_and_number_cells() {
        let shared = r#"<sst><si><t>Item</t></si><si><r><t>Pri</t></r><r><t>ce</t></r></si></sst>"#;
        let sheet1 = r#"<worksheet><sheetData><row r="1"><c r="A1" t="s"><v>0</v></c><c r="B1" t="s"><v>1</v></c></row><row r="2"><c r="A2" t="inlineStr"><is><t>Tea &lt;green&gt;</t></is></c><c r="B2"><v>4.5</v></c><c r="C2"/></row></sheetData></worksheet>"#;
        let bytes = archive(&[
            ("xl/sharedStrings.xml", shared),
            ("xl/worksheets/sheet1.xml", sheet1),
        ]);
        assert_eq!(
            extract("xlsx", &bytes).unwrap(),
            "Sheet 1\nItem\tPrice\nTea <green>\t4.5"
        );
    }

    #[test]
    fn broken_empty_and_other_files_are_refused() {
        assert_eq!(extract("docx", b"not a zip"), Err(OfficeError::Broken));
        assert_eq!(extract("pdf", b"%PDF"), Err(OfficeError::NotOffice));
        let empty = archive(&[("word/document.xml", "<w:document><w:p/></w:document>")]);
        assert_eq!(extract("docx", &empty), Err(OfficeError::Empty));
        let blank = archive(&[("ppt/slides/slide1.xml", "<p:sld/>")]);
        assert_eq!(extract("pptx", &blank), Err(OfficeError::Empty));
        let no_doc = archive(&[("other.xml", "<x/>")]);
        assert_eq!(extract("docx", &no_doc), Err(OfficeError::Broken));
    }

    #[test]
    fn long_text_is_cut() {
        let doc = format!("<w:p><w:t>{}</w:t></w:p>", "a".repeat(MAX_CHARS + 50));
        let bytes = archive(&[("word/document.xml", &doc)]);
        assert_eq!(extract("docx", &bytes).unwrap().chars().count(), MAX_CHARS);
    }

    #[test]
    fn base64_round_trips_and_rejects_junk() {
        assert_eq!(decode_base64("aGVsbG8=").unwrap(), b"hello");
        assert_eq!(decode_base64("aGk").unwrap(), b"hi");
        assert_eq!(decode_base64("").unwrap(), b"");
        assert_eq!(decode_base64("/+8=").unwrap(), [0xff, 0xef]);
        assert!(decode_base64("a b").is_none());
        assert!(decode_base64("ä").is_none());
    }

    #[test]
    fn stray_ampersands_survive() {
        assert_eq!(unescape("a & b &bogus; &amp;"), "a & b &bogus; &");
    }
}
