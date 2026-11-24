//! Bounded excerpts for automatic speech; limits count Unicode characters, not bytes.
const LIMIT: usize = 800;

pub fn speak_excerpt(answer: &str) -> String {
    let answer = answer.trim();
    if answer.chars().count() <= LIMIT {
        return answer.to_string();
    }
    let prefix: String = answer.chars().take(LIMIT).collect();
    if let Some(end) = prefix
        .rfind("\n\n")
        .into_iter()
        .chain(prefix.rfind("\r\n\r\n"))
        .max()
        .filter(|end| *end > 0)
    {
        return prefix[..end].trim_end().to_string();
    }
    // One long paragraph: stop at a word boundary when possible.
    let end = prefix
        .rfind(char::is_whitespace)
        .filter(|end| *end > 0)
        .unwrap_or(prefix.len());
    prefix[..end].trim_end().to_string()
}

/// How long each piece of a read-aloud text is, in characters. A streamed voice starts about 2 s
/// after a request whatever the length, and each request counts against the provider's rate
/// limit, so pieces are big; the first is the smaller so the second request starts early.
const PLAN: [usize; 3] = [300, 600, 600];

fn target(n: usize) -> usize {
    PLAN[n.min(PLAN.len() - 1)]
}

fn sentence_end(c: char) -> bool {
    matches!(
        c,
        '.' | '!'
            | '?'
            | '\u{2026}'
            | '\u{3002}'
            | '\u{ff01}'
            | '\u{ff1f}'
            | '\u{61f}'
            | '\u{6d4}'
            | '\n'
    )
}

/// Splits `text` into pieces to speak one after another. Pieces end at sentence ends where they
/// can, at a word otherwise, and never cut a character. Nothing is dropped.
pub fn pieces(text: &str) -> Vec<String> {
    let mut sentences: Vec<String> = Vec::new();
    let mut cur = String::new();
    for c in text.trim().chars() {
        cur.push(c);
        if sentence_end(c) {
            sentences.push(std::mem::take(&mut cur));
        }
    }
    sentences.push(cur);
    let mut out: Vec<String> = Vec::new();
    let mut piece = String::new();
    let flush = |piece: &mut String, out: &mut Vec<String>| {
        let t = piece.trim();
        if !t.is_empty() {
            out.push(t.to_string());
        }
        piece.clear();
    };
    for s in sentences {
        let goal = target(out.len());
        let len = piece.chars().count();
        let add = s.chars().count();
        if len > 0 && len + add > goal {
            flush(&mut piece, &mut out);
        }
        let goal = target(out.len());
        if s.chars().count() > goal {
            // A sentence longer than a piece: cut it at spaces, then anywhere.
            let mut rest = s.as_str();
            while rest.chars().count() > target(out.len()) {
                let goal = target(out.len());
                let head: String = rest.chars().take(goal).collect();
                let cut = head
                    .rfind(char::is_whitespace)
                    .filter(|i| *i > 0)
                    .unwrap_or(head.len());
                flush(&mut piece, &mut out);
                out.push(rest[..cut].trim().to_string());
                rest = rest[cut..].trim_start();
            }
            piece.push_str(rest);
        } else {
            piece.push_str(&s);
        }
    }
    flush(&mut piece, &mut out);
    out.retain(|p| !p.is_empty());
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn short_answers_are_complete() {
        assert_eq!(
            speak_excerpt("  Hello.\n\nSecond paragraph.  "),
            "Hello.\n\nSecond paragraph."
        );
        assert_eq!(speak_excerpt("  "), "");
        assert_eq!(speak_excerpt(&"a".repeat(800)).len(), 800);
    }
    #[test]
    fn long_answers_end_at_a_paragraph() {
        let answer = format!(
            "First paragraph.\n\nSecond paragraph.\n\n{}",
            "more ".repeat(200)
        );
        assert_eq!(
            speak_excerpt(&answer),
            "First paragraph.\n\nSecond paragraph."
        );
    }
    #[test]
    fn windows_paragraphs_are_kept_whole() {
        let answer = format!("First.\r\n\r\nSecond.\r\n\r\n{}", "long ".repeat(200));
        assert_eq!(speak_excerpt(&answer), "First.\r\n\r\nSecond.");
    }

    #[test]
    fn long_paragraph_stops_at_a_word() {
        let excerpt = speak_excerpt(&"word ".repeat(300));
        assert!(excerpt.chars().count() <= 800);
        assert!(excerpt.ends_with("word"));
    }
    #[test]
    fn unicode_without_spaces_is_bounded_and_valid() {
        assert_eq!(speak_excerpt(&"\u{754c}".repeat(900)).chars().count(), 800);
        assert_eq!(speak_excerpt(&"\u{1f642}".repeat(900)).chars().count(), 800);
    }

    fn squash(s: &str) -> String {
        s.split_whitespace().collect()
    }

    #[test]
    fn a_short_text_is_one_piece_and_blank_is_none() {
        assert_eq!(pieces("  Hello there.  "), vec!["Hello there."]);
        assert!(pieces("   \n ").is_empty());
    }

    #[test]
    fn a_long_text_is_a_few_pieces_the_first_the_smallest() {
        let text = "This is a sentence of about forty characters. ".repeat(40); // about 1800 characters
        let p = pieces(&text);
        assert!(p.len() >= 3 && p.len() <= 5, "few requests: {}", p.len());
        assert!(p[0].chars().count() <= 300, "{}", p[0].chars().count());
        assert!(
            p.iter().all(|x| x.ends_with('.')),
            "pieces end at a sentence"
        );
        assert_eq!(squash(&p.join(" ")), squash(&text), "nothing lost");
    }

    #[test]
    fn a_text_that_fits_one_piece_is_one_request() {
        let text = "One short answer. It has two sentences.";
        assert_eq!(pieces(text), vec![text]);
    }

    #[test]
    fn later_pieces_may_be_longer_but_stay_bounded() {
        let text = "Word one two three four five six. ".repeat(80);
        let p = pieces(&text);
        for (n, piece) in p.iter().enumerate() {
            assert!(
                piece.chars().count() <= target(n),
                "{n}: {}",
                piece.chars().count()
            );
        }
        assert_eq!(squash(&p.join(" ")), squash(&text));
    }

    #[test]
    fn a_sentence_without_punctuation_is_cut_at_words() {
        let text = "alpha beta gamma delta ".repeat(40);
        let p = pieces(&text);
        assert!(p.iter().all(|x| !x.starts_with(' ') && !x.ends_with(' ')));
        assert!(
            p.iter().all(|x| x
                .split(' ')
                .all(|w| ["alpha", "beta", "gamma", "delta"].contains(&w))),
            "no word is cut"
        );
        assert_eq!(squash(&p.join(" ")), squash(&text));
    }

    #[test]
    fn arabic_french_and_cjk_sentences_split_and_stay_valid() {
        let ar = "\u{645}\u{631}\u{62d}\u{628}\u{627} \u{628}\u{643}. \u{643}\u{64a}\u{641} \u{62d}\u{627}\u{644}\u{643}\u{61f} ".repeat(30);
        let fr = "Il était une fois une très longue histoire qui ne finit pas ! Vraiment ? Oui… "
            .repeat(20);
        let cjk = "\u{754c}\u{3002}".repeat(300) + &"\u{754c}".repeat(500);
        for text in [ar, fr, cjk] {
            let p = pieces(&text);
            assert!(p.len() > 1);
            for (n, piece) in p.iter().enumerate() {
                assert!(piece.chars().count() <= target(n));
            }
            assert_eq!(squash(&p.join(" ")), squash(&text));
        }
    }
}
