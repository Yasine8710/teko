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
}
