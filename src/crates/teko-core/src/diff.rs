//! Word diff for the Fix/Rewrite preview: words and whitespace runs are tokens, LCS over tokens.

use serde::Serialize;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Same,
    Del,
    Ins,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Seg {
    pub kind: Kind,
    pub text: String,
}

/// Above this many token pairs the LCS table gets too big; the preview then shows the whole
/// old text struck and the whole new text inserted.
const MAX_CELLS: usize = 4_000_000;

fn tokens(s: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut start = 0;
    let mut prev_ws = None;
    for (i, c) in s.char_indices() {
        let ws = c.is_whitespace();
        if prev_ws.is_some_and(|p| p != ws) {
            out.push(&s[start..i]);
            start = i;
        }
        prev_ws = Some(ws);
    }
    if start < s.len() {
        out.push(&s[start..]);
    }
    out
}

fn push(out: &mut Vec<Seg>, kind: Kind, text: &str) {
    match out.last_mut() {
        Some(last) if last.kind == kind => last.text.push_str(text),
        _ => out.push(Seg {
            kind,
            text: text.to_string(),
        }),
    }
}

/// Segments that rebuild `old` from Same+Del and `new` from Same+Ins. Adjacent segments of one
/// kind are merged; deletions come before insertions at each change.
pub fn word_diff(old: &str, new: &str) -> Vec<Seg> {
    let (a, b) = (tokens(old), tokens(new));
    let mut out = Vec::new();
    if a.len().saturating_mul(b.len()) > MAX_CELLS {
        push(&mut out, Kind::Del, old);
        push(&mut out, Kind::Ins, new);
        out.retain(|s| !s.text.is_empty());
        return out;
    }
    // lcs[i][j] = LCS length of a[i..] and b[j..].
    let w = b.len() + 1;
    let mut lcs = vec![0u32; (a.len() + 1) * w];
    for i in (0..a.len()).rev() {
        for j in (0..b.len()).rev() {
            lcs[i * w + j] = if a[i] == b[j] {
                lcs[(i + 1) * w + j + 1] + 1
            } else {
                lcs[(i + 1) * w + j].max(lcs[i * w + j + 1])
            };
        }
    }
    let (mut i, mut j) = (0, 0);
    let mut ins = String::new(); // held back so a change reads "del then ins"
    while i < a.len() || j < b.len() {
        if i < a.len() && j < b.len() && a[i] == b[j] {
            if !ins.is_empty() {
                push(&mut out, Kind::Ins, &std::mem::take(&mut ins));
            }
            push(&mut out, Kind::Same, a[i]);
            i += 1;
            j += 1;
        } else if j < b.len() && (i == a.len() || lcs[i * w + j + 1] >= lcs[(i + 1) * w + j]) {
            ins.push_str(b[j]);
            j += 1;
        } else {
            push(&mut out, Kind::Del, a[i]);
            i += 1;
        }
    }
    if !ins.is_empty() {
        push(&mut out, Kind::Ins, &ins);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rebuild(segs: &[Seg], skip: Kind) -> String {
        segs.iter()
            .filter(|s| s.kind != skip)
            .map(|s| s.text.as_str())
            .collect()
    }

    fn seg(kind: Kind, text: &str) -> Seg {
        Seg {
            kind,
            text: text.into(),
        }
    }

    #[test]
    fn one_word_changed() {
        assert_eq!(
            word_diff("the cat sat", "the dog sat"),
            vec![
                seg(Kind::Same, "the "),
                seg(Kind::Del, "cat"),
                seg(Kind::Ins, "dog"),
                seg(Kind::Same, " sat"),
            ]
        );
    }

    #[test]
    fn identical_is_one_same_segment() {
        assert_eq!(
            word_diff("a b\nc", "a b\nc"),
            vec![seg(Kind::Same, "a b\nc")]
        );
    }

    #[test]
    fn empty_sides() {
        assert_eq!(word_diff("", ""), vec![]);
        assert_eq!(word_diff("", "hi there"), vec![seg(Kind::Ins, "hi there")]);
        assert_eq!(word_diff("bye", ""), vec![seg(Kind::Del, "bye")]);
    }

    #[test]
    fn rebuilds_both_sides() {
        let (old, new) = (
            "Our meeting is moved to thursday becuase the client cant come\non monday.",
            "Our meeting is moved to Thursday, because the client can't come\non Monday.",
        );
        let d = word_diff(old, new);
        assert_eq!(rebuild(&d, Kind::Ins), old);
        assert_eq!(rebuild(&d, Kind::Del), new);
        assert!(
            d.windows(2).all(|p| p[0].kind != p[1].kind),
            "merged: {d:?}"
        );
    }

    #[test]
    fn unicode_and_crlf() {
        let d = word_diff("مرحبا  عالم\r\nx", "مرحبا عالم\r\ny");
        assert_eq!(rebuild(&d, Kind::Ins), "مرحبا  عالم\r\nx");
        assert_eq!(rebuild(&d, Kind::Del), "مرحبا عالم\r\ny");
    }

    #[test]
    fn huge_input_falls_back_to_whole_replace() {
        let old = "a ".repeat(3000);
        let new = "b ".repeat(3000);
        let d = word_diff(&old, &new);
        assert_eq!(d, vec![seg(Kind::Del, &old), seg(Kind::Ins, &new)]);
    }

    #[test]
    fn serializes_for_the_ui() {
        let j = serde_json::to_string(&word_diff("a", "b")).unwrap();
        assert_eq!(
            j,
            r#"[{"kind":"del","text":"a"},{"kind":"ins","text":"b"}]"#
        );
    }
}
