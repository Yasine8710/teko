//! Spoken requests that point at the selected text ("make this shorter", "traduis ce texte"):
//! does the sentence refer to the selection, and which built-in action does its verb name?
//! English, French, Spanish, German and Arabic. Matching is on whole words after folding case,
//! accents and Arabic spelling variants, so "Corrige ça", "CORRIGE CA" and "corrige ça." agree.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Reference {
    /// The built-in action the verb names (fix, rewrite, translate, explain, summarize, simplify),
    /// or None when the sentence is a free instruction to run as an Ask about the selection.
    pub action: Option<&'static str>,
}

/// Lowercase, no accents, Arabic marks and variant letters unified, punctuation as single spaces.
pub fn fold(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push(' ');
    for c in s.chars().flat_map(char::to_lowercase) {
        let c = match c {
            'à' | 'á' | 'â' | 'ä' | 'ã' | 'å' => 'a',
            'è' | 'é' | 'ê' | 'ë' => 'e',
            'ì' | 'í' | 'î' | 'ï' => 'i',
            'ò' | 'ó' | 'ô' | 'ö' | 'õ' => 'o',
            'ù' | 'ú' | 'û' | 'ü' => 'u',
            'ç' => 'c',
            'ñ' => 'n',
            'أ' | 'إ' | 'آ' => 'ا',
            'ة' => 'ه',
            'ى' => 'ي',
            '\u{64b}'..='\u{652}' | '\u{640}' => continue, // Arabic marks and tatweel
            c if c.is_alphanumeric() => c,
            _ => ' ',
        };
        if c == ' ' && out.ends_with(' ') {
            continue;
        }
        if c == 'ß' {
            out.push_str("ss");
        } else {
            out.push(c);
        }
    }
    if !out.ends_with(' ') {
        out.push(' ');
    }
    out
}

/// Words that point at the selection.
const POINTERS: &[&str] = &[
    // English
    "this",
    "these",
    "selected",
    "selection",
    "highlighted",
    // French
    "ce texte",
    "cette phrase",
    "ce paragraphe",
    "ce passage",
    "ce message",
    "ce mail",
    "ces mots",
    "ceci",
    "cela",
    "ca",
    "la selection",
    "selectionne",
    "selectionnee",
    "selectionnes",
    "selectionnees",
    "mis en surbrillance",
    // Spanish
    "este texto",
    "esta frase",
    "este parrafo",
    "este mensaje",
    "estas palabras",
    "esto",
    "lo seleccionado",
    "la seleccion",
    "seleccionado",
    "seleccionada",
    "resaltado",
    "resaltada",
    // German
    "diesen text",
    "diesen satz",
    "diesen absatz",
    "diese nachricht",
    "dies",
    "das hier",
    "die auswahl",
    "markierte",
    "markierten",
    "markierter",
    "ausgewahlte",
    "ausgewahlten",
    "diesen",
    // Arabic
    "هذا النص",
    "هذه الجمله",
    "هذه الفقره",
    "هذا",
    "هذه",
    "هذي",
    "المحدد",
    "المحدده",
    "المظلل",
    "التحديد",
];

/// (action, verbs and phrases) in the five languages.
const VERBS: &[(&str, &[&str])] = &[
    (
        "fix",
        &[
            "fix",
            "correct",
            "proofread",
            "spellcheck",
            "corrige",
            "corriger",
            "orthographe",
            "corregir",
            "ortografia",
            "korrigiere",
            "korrigieren",
            "rechtschreibung",
            "صحح",
            "تصحيح",
            "اصلح",
        ],
    ),
    (
        "rewrite",
        &[
            "rewrite",
            "reword",
            "rephrase",
            "polish",
            "reecris",
            "reecrire",
            "reformule",
            "reformuler",
            "reescribe",
            "reescribir",
            "reformula",
            "formuliere ... um",
            "umformulieren",
            "schreib ... um",
            "schreibe ... um",
            "اعد صياغه",
            "اعد كتابه",
            "حسن",
        ],
    ),
    (
        "translate",
        &[
            "translate",
            "traduis",
            "traduire",
            "traduce",
            "traducir",
            "ubersetze",
            "ubersetzen",
            "uebersetze",
            "ترجم",
            "ترجمه",
        ],
    ),
    (
        "explain",
        &[
            "explain",
            "explique",
            "expliquer",
            "explica",
            "explicar",
            "erklare",
            "erklaere",
            "erklaren",
            "اشرح",
            "وضح",
            "شرح",
        ],
    ),
    (
        "summarize",
        &[
            "summarize",
            "summarise",
            "summary",
            "resume",
            "resumer",
            "resumir",
            "zusammenfassen",
            "zusammenfassung",
            "fasse ... zusammen",
            "لخص",
            "تلخيص",
        ],
    ),
    (
        "simplify",
        &[
            "simplify",
            "simplifie",
            "simplifier",
            "simplifica",
            "simplificar",
            "vereinfache",
            "vereinfachen",
            "بسط",
            "تبسيط",
        ],
    ),
];

/// Whether `phrase` is in `folded`. "a ... b" means a then b later, for separable verbs (German
/// "fasse das hier zusammen").
fn has(folded: &str, phrase: &str) -> bool {
    let mut at = 0;
    for part in phrase.split("...") {
        let p = fold(part);
        match folded[at..].find(p.as_str()) {
            Some(i) => at += i + p.len() - 1, // the shared space may start the next part
            None => return false,
        }
    }
    true
}

/// Places on the screen a sentence can point at ("what is on my screen", "explain this error").
/// Not just "screen": "turn off my screen" is a plain question.
const SCREEN: &[&str] = &[
    "on my screen",
    "on the screen",
    "on screen",
    "this error",
    "this dialog",
    "this image",
    "sur mon ecran",
    "sur l ecran",
    "a l ecran",
    "cette erreur",
    "cette image",
    "en mi pantalla",
    "en la pantalla",
    "este error",
    "esta imagen",
    "auf meinem bildschirm",
    "auf dem bildschirm",
    "diesen fehler",
    "dieses bild",
    "على شاشتي",
    "على الشاشه",
    "هذا الخطا",
    "هذه الصوره",
];

/// Whether `heard` asks about what is on the screen, so the area picker should open.
pub fn about_screen(heard: &str) -> bool {
    let folded = fold(heard);
    SCREEN.iter().any(|p| has(&folded, p))
}

/// Some(reference) when `heard` points at the selection; None for a plain question.
pub fn about_selection(heard: &str) -> Option<Reference> {
    let folded = fold(heard);
    if !POINTERS.iter().any(|p| has(&folded, p)) {
        return None;
    }
    let action = VERBS
        .iter()
        .find(|(_, words)| words.iter().any(|w| has(&folded, w)))
        .map(|(id, _)| *id);
    Some(Reference { action })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn act(s: &str) -> Option<Option<&'static str>> {
        about_selection(s).map(|r| r.action)
    }

    #[test]
    fn screen_questions_open_the_picker() {
        for yes in [
            "What is on my screen?",
            "explain this error",
            "Qu'est-ce qu'il y a sur mon écran",
            "traduis cette erreur",
            "qué hay en la pantalla",
            "was bedeutet dieser Fehler auf dem Bildschirm",
            "ماذا على شاشتي",
        ] {
            assert!(about_screen(yes), "{yes}");
        }
        for no in [
            "how do I turn off my screen",
            "what is the capital of France",
            "an error occurred",
        ] {
            assert!(!about_screen(no), "{no}");
        }
    }

    #[test]
    fn english() {
        assert_eq!(act("Make this shorter"), Some(None));
        assert_eq!(act("Fix this text, please."), Some(Some("fix")));
        assert_eq!(act("rewrite the selected paragraph"), Some(Some("rewrite")));
        assert_eq!(act("Translate this"), Some(Some("translate")));
        assert_eq!(act("explain what is highlighted"), Some(Some("explain")));
        assert_eq!(act("Summarize the selection"), Some(Some("summarize")));
        assert_eq!(act("what is the capital of France"), None);
        assert_eq!(act("thistle is a plant"), None, "whole words only");
    }

    #[test]
    fn french() {
        assert_eq!(act("Rends ce texte plus court"), Some(None));
        assert_eq!(act("Corrige ça"), Some(Some("fix")));
        assert_eq!(act("CORRIGE CA !"), Some(Some("fix")));
        assert_eq!(act("traduis cette phrase"), Some(Some("translate")));
        assert_eq!(act("résume la sélection"), Some(Some("summarize")));
        assert_eq!(act("reformule ce paragraphe"), Some(Some("rewrite")));
        assert_eq!(act("quelle heure est-il"), None);
    }

    #[test]
    fn spanish() {
        assert_eq!(act("Hazlo más corto, esto"), Some(None));
        assert_eq!(act("corrige este texto"), Some(Some("fix")));
        assert_eq!(act("traduce lo seleccionado"), Some(Some("translate")));
        assert_eq!(act("explica esta frase"), Some(Some("explain")));
        assert_eq!(act("resume la selección"), Some(Some("summarize")));
        assert_eq!(act("qué tiempo hace hoy"), None);
    }

    #[test]
    fn german() {
        assert_eq!(act("Mach diesen Text kürzer"), Some(None));
        assert_eq!(act("Korrigiere diesen Satz"), Some(Some("fix")));
        assert_eq!(act("übersetze die Auswahl"), Some(Some("translate")));
        assert_eq!(act("Erkläre den markierten Text"), Some(Some("explain")));
        assert_eq!(act("fasse das hier zusammen"), Some(Some("summarize")));
        assert_eq!(act("wie spät ist es"), None);
    }

    #[test]
    fn arabic() {
        assert_eq!(act("اجعل هذا النص أقصر"), Some(None));
        assert_eq!(act("صحّح هذا النص"), Some(Some("fix")));
        assert_eq!(act("ترجم هذه الجملة"), Some(Some("translate")));
        assert_eq!(act("اشرح النص المحدد"), Some(Some("explain")));
        assert_eq!(act("لخّص هذا"), Some(Some("summarize")));
        assert_eq!(act("ما هي عاصمة فرنسا"), None);
    }

    #[test]
    fn folding_handles_accents_marks_and_punctuation() {
        assert_eq!(fold("  Écris-moi ÇA !! "), " ecris moi ca ");
        assert_eq!(fold("Straße"), " strasse ");
        assert_eq!(fold("أُرِيدُ"), " اريد ");
        assert_eq!(about_selection(""), None);
        assert_eq!(about_selection("   "), None);
    }
}
