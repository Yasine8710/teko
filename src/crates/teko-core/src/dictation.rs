//! Dictation clean-up: what a transcript needs before it is typed into another app. The AI is asked
//! for clean text already; these rules are the safety net (filler words, stutters, spacing, the first
//! capital) and work the same for English, French, Spanish, German and Arabic.

use crate::spoken::fold;

/// Hesitation sounds, folded (no accents, lowercase). Real words that can also be fillers ("like",
/// "este", "ben") are not here: dropping them would change the meaning.
const FILLERS: &[&str] = &[
    // English
    "um", "umm", "uh", "uhh", "er", "erm", "hmm", "hm", "mmm", // French
    "euh", "euhh", "heu", "hum", // Spanish
    "eh", "ehh", "em", "emm", // German
    "ah", "ahm", "ehm", "ohm", "hmm", // Arabic
    "امم", "اممم", "ممم", "همم", "ااه",
];

fn is_filler(word: &str) -> bool {
    let core = fold(word.trim_matches(|c: char| !c.is_alphanumeric()));
    let core = core.trim();
    !core.is_empty() && FILLERS.contains(&core)
}

fn sentence_end(c: char) -> bool {
    matches!(c, '.' | '!' | '?' | '\u{61f}' | '\u{2026}')
}

/// The transcript as it should be typed.
pub fn clean(raw: &str) -> String {
    let mut words: Vec<String> = Vec::new();
    for token in raw.split_whitespace() {
        if is_filler(token) {
            // "so, um." keeps the full stop it carried.
            if let Some(end) = token.chars().last().filter(|c| sentence_end(*c)) {
                if let Some(prev) = words.last_mut() {
                    if !prev.ends_with(sentence_end) {
                        prev.push(end);
                    }
                }
            }
            continue;
        }
        // A comma left alone by a dropped filler ("is , er , ready") must not double up.
        let marks = |c: char| matches!(c, ',' | '.' | '!' | '?' | '\u{60c}' | '\u{61f}');
        if token.chars().all(marks) && words.last().is_some_and(|p| p.ends_with(marks)) {
            continue;
        }
        // "the the" said once by mistake is one "the".
        if words
            .last()
            .is_some_and(|p| fold(p) == fold(token) && token.chars().all(char::is_alphabetic))
        {
            continue;
        }
        words.push(token.to_string());
    }
    let mut text = words.join(" ");
    // A space never comes before , . ! ? (Latin and Arabic marks); colons stay for emoticons.
    for mark in [",", ".", "!", "?", "\u{60c}", "\u{61f}"] {
        text = text.replace(&format!(" {mark}"), mark);
    }
    capitalize_first(&text)
}

fn capitalize_first(s: &str) -> String {
    let mut chars = s.chars();
    match chars.next() {
        Some(c) if c.is_lowercase() => c.to_uppercase().chain(chars).collect(),
        Some(c) => std::iter::once(c).chain(chars).collect(),
        None => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn english_fillers_stutters_and_capital() {
        assert_eq!(
            clean("um so I think uh we should go"),
            "So I think we should go"
        );
        assert_eq!(
            clean("the the plan is , er , ready ."),
            "The plan is, ready."
        );
        assert_eq!(clean("Hmm. okay"), "Okay");
        assert_eq!(
            clean("I like it, like really"),
            "I like it, like really",
            "real words stay"
        );
    }

    #[test]
    fn french() {
        assert_eq!(
            clean("euh je pense que euh c'est bon"),
            "Je pense que c'est bon"
        );
        assert_eq!(clean("heu bonjour , ça va ?"), "Bonjour, ça va?");
        assert_eq!(clean("c'est très très bien"), "C'est très bien");
    }

    #[test]
    fn spanish() {
        assert_eq!(clean("eh hola , cómo estás"), "Hola, cómo estás");
        assert_eq!(clean("em creo que sí"), "Creo que sí");
        assert_eq!(
            clean("este es un texto"),
            "Este es un texto",
            "este is a real word"
        );
    }

    #[test]
    fn german() {
        assert_eq!(clean("ähm ich glaube äh das passt"), "Ich glaube das passt");
        assert_eq!(clean("also ehm ja ."), "Also ja.");
        assert_eq!(clean("das ist ist gut"), "Das ist gut");
    }

    #[test]
    fn arabic() {
        assert_eq!(
            clean("اممم مرحبا كيف حالك \u{61f}"),
            "مرحبا كيف حالك\u{61f}"
        );
        assert_eq!(clean("أنا ااه أريد القهوة"), "أنا أريد القهوة");
        assert_eq!(clean("نعم نعم"), "نعم", "a stutter in Arabic");
    }

    #[test]
    fn empty_and_only_fillers_are_empty() {
        assert_eq!(clean(""), "");
        assert_eq!(clean("   "), "");
        assert_eq!(clean("um uh er"), "");
    }

    #[test]
    fn numbers_and_symbols_are_not_stutters() {
        assert_eq!(clean("call 11 11"), "Call 11 11");
        assert_eq!(clean("ok :) :)"), "Ok :) :)");
    }
}
