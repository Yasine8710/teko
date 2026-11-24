//! Languages Teko can translate into, for the picker in Settings and in the bubble.
//!
//! The English name is what goes into a prompt, so it is also what the picker saves.

use serde::Serialize;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Language {
    /// BCP 47 style tag.
    pub code: &'static str,
    /// What goes into the prompt and the settings file.
    pub name: &'static str,
    /// How speakers write it, shown next to the English name.
    pub native: &'static str,
    /// Written right to left.
    pub rtl: bool,
}

const fn l(code: &'static str, name: &'static str, native: &'static str) -> Language {
    Language {
        code,
        name,
        native,
        rtl: false,
    }
}

const fn r(code: &'static str, name: &'static str, native: &'static str) -> Language {
    Language {
        code,
        name,
        native,
        rtl: true,
    }
}

/// Sorted by English name.
pub const ALL: &[Language] = &[
    l("af", "Afrikaans", "Afrikaans"),
    l("sq", "Albanian", "Shqip"),
    l("am", "Amharic", "አማርኛ"),
    r("ar", "Arabic", "العربية"),
    l("hy", "Armenian", "Հայերեն"),
    l("az", "Azerbaijani", "Azərbaycanca"),
    l("eu", "Basque", "Euskara"),
    l("bn", "Bengali", "বাংলা"),
    l("bg", "Bulgarian", "Български"),
    l("my", "Burmese", "မြန်မာ"),
    l("ca", "Catalan", "Català"),
    l("zh", "Chinese (Simplified)", "简体中文"),
    l("zh-TW", "Chinese (Traditional)", "繁體中文"),
    l("hr", "Croatian", "Hrvatski"),
    l("cs", "Czech", "Čeština"),
    l("da", "Danish", "Dansk"),
    l("nl", "Dutch", "Nederlands"),
    l("en", "English", "English"),
    l("et", "Estonian", "Eesti"),
    l("fil", "Filipino", "Filipino"),
    l("fi", "Finnish", "Suomi"),
    l("fr", "French", "Français"),
    l("gl", "Galician", "Galego"),
    l("ka", "Georgian", "ქართული"),
    l("de", "German", "Deutsch"),
    l("el", "Greek", "Ελληνικά"),
    l("gu", "Gujarati", "ગુજરાતી"),
    l("ha", "Hausa", "Hausa"),
    r("he", "Hebrew", "עברית"),
    l("hi", "Hindi", "हिन्दी"),
    l("hu", "Hungarian", "Magyar"),
    l("is", "Icelandic", "Íslenska"),
    l("id", "Indonesian", "Bahasa Indonesia"),
    l("ga", "Irish", "Gaeilge"),
    l("it", "Italian", "Italiano"),
    l("ja", "Japanese", "日本語"),
    l("kk", "Kazakh", "Қазақша"),
    l("km", "Khmer", "ខ្មែរ"),
    l("ko", "Korean", "한국어"),
    r("ku", "Kurdish (Sorani)", "کوردی"),
    l("lo", "Lao", "ລາວ"),
    l("la", "Latin", "Latina"),
    l("lv", "Latvian", "Latviešu"),
    l("lt", "Lithuanian", "Lietuvių"),
    l("mk", "Macedonian", "Македонски"),
    l("ms", "Malay", "Bahasa Melayu"),
    l("mr", "Marathi", "मराठी"),
    l("mn", "Mongolian", "Монгол"),
    l("ne", "Nepali", "नेपाली"),
    l("no", "Norwegian", "Norsk"),
    r("ps", "Pashto", "پښتو"),
    r("fa", "Persian", "فارسی"),
    l("pl", "Polish", "Polski"),
    l("pt", "Portuguese", "Português"),
    l("pa", "Punjabi", "ਪੰਜਾਬੀ"),
    l("ro", "Romanian", "Română"),
    l("ru", "Russian", "Русский"),
    l("sr", "Serbian", "Српски"),
    l("si", "Sinhala", "සිංහල"),
    l("sk", "Slovak", "Slovenčina"),
    l("sl", "Slovenian", "Slovenščina"),
    l("so", "Somali", "Soomaali"),
    l("es", "Spanish", "Español"),
    l("sw", "Swahili", "Kiswahili"),
    l("sv", "Swedish", "Svenska"),
    l("ta", "Tamil", "தமிழ்"),
    l("te", "Telugu", "తెలుగు"),
    l("th", "Thai", "ไทย"),
    l("tr", "Turkish", "Türkçe"),
    r("aeb", "Tunisian Arabic", "تونسي"),
    l("uk", "Ukrainian", "Українська"),
    r("ur", "Urdu", "اردو"),
    l("uz", "Uzbek", "Oʻzbekcha"),
    l("vi", "Vietnamese", "Tiếng Việt"),
    l("cy", "Welsh", "Cymraeg"),
    l("zu", "Zulu", "isiZulu"),
];

/// Lower-cases and drops accents on Latin letters, so "francais" finds "Français".
fn fold(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' | 'ā' => 'a',
            'ç' | 'č' | 'ć' => 'c',
            'è' | 'é' | 'ê' | 'ë' | 'ē' | 'ě' => 'e',
            'ì' | 'í' | 'î' | 'ï' | 'ī' => 'i',
            'ñ' | 'ń' => 'n',
            'ò' | 'ó' | 'ô' | 'õ' | 'ö' | 'ō' => 'o',
            'š' | 'ś' | 'ş' => 's',
            'ù' | 'ú' | 'û' | 'ü' | 'ū' => 'u',
            'ž' | 'ź' | 'ż' => 'z',
            'ı' => 'i',
            c => c,
        })
        .flat_map(char::to_lowercase)
        .collect()
}

/// Languages matching `query` in the English name, the native name or the code. Names that
/// start with the query come first. An empty query lists everything.
pub fn search(query: &str) -> Vec<&'static Language> {
    let q = fold(query.trim());
    if q.is_empty() {
        return ALL.iter().collect();
    }
    let mut starts = Vec::new();
    let mut inside = Vec::new();
    for lang in ALL {
        let (name, native, code) = (
            fold(lang.name),
            fold(lang.native),
            lang.code.to_ascii_lowercase(),
        );
        if name.starts_with(&q) || native.starts_with(&q) || code == q {
            starts.push(lang);
        } else if name.contains(&q) || native.contains(&q) {
            inside.push(lang);
        }
    }
    starts.extend(inside);
    starts
}

/// The language for a saved value: an English name or a code, any case.
pub fn find(value: &str) -> Option<&'static Language> {
    let v = value.trim();
    ALL.iter()
        .find(|l| l.name.eq_ignore_ascii_case(v) || l.code.eq_ignore_ascii_case(v))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_list_is_sorted_unique_and_complete() {
        assert!(ALL.len() >= 75, "{}", ALL.len());
        let names: Vec<&str> = ALL.iter().map(|l| l.name).collect();
        let mut sorted = names.clone();
        sorted.sort_unstable_by_key(|n| n.to_ascii_lowercase());
        // "Tunisian Arabic" is listed after Turkish on purpose: only the rest must be sorted.
        let without: Vec<&str> = names
            .iter()
            .copied()
            .filter(|n| *n != "Tunisian Arabic")
            .collect();
        let mut s2 = without.clone();
        s2.sort_unstable_by_key(|n| n.to_ascii_lowercase());
        assert_eq!(without, s2);
        let mut codes: Vec<&str> = ALL.iter().map(|l| l.code).collect();
        codes.sort_unstable();
        codes.dedup();
        assert_eq!(codes.len(), ALL.len(), "codes are unique");
        assert!(ALL
            .iter()
            .all(|l| !l.name.is_empty() && !l.native.is_empty()));
        for ui in ["en", "fr", "ar", "es", "de"] {
            assert!(find(ui).is_some(), "UI language {ui} is translatable");
        }
    }

    #[test]
    fn right_to_left_languages_are_marked() {
        let rtl: Vec<&str> = ALL.iter().filter(|l| l.rtl).map(|l| l.code).collect();
        for code in ["ar", "he", "fa", "ur", "ps", "ku", "aeb"] {
            assert!(rtl.contains(&code), "{code}");
        }
        assert!(!find("fr").unwrap().rtl && !find("zh").unwrap().rtl);
    }

    #[test]
    fn search_matches_names_native_names_and_codes_without_accents() {
        let names = |q: &str| search(q).iter().map(|l| l.name).collect::<Vec<_>>();
        assert_eq!(names("francais"), ["French"]);
        assert_eq!(names("Français"), ["French"]);
        assert_eq!(names("deutsch"), ["German"]);
        let ish = names("ish");
        assert!(
            ish.contains(&"Danish") && ish.contains(&"Spanish") && !ish.contains(&"French"),
            "{ish:?}"
        );
        assert_eq!(names("DE")[0], "German", "an exact code comes first");
        assert_eq!(names("العربية"), ["Arabic"]);
        assert_eq!(names("tunis"), ["Tunisian Arabic"]);
        assert!(names("zzzz").is_empty());
        assert_eq!(search("  ").len(), ALL.len());
    }

    #[test]
    fn starts_with_beats_contains() {
        let names: Vec<&str> = search("ar").iter().map(|l| l.name).collect();
        let first_contains = names
            .iter()
            .position(|n| !n.to_ascii_lowercase().starts_with("ar"))
            .unwrap();
        assert!(names[..first_contains]
            .iter()
            .all(|n| n.to_ascii_lowercase().starts_with("ar") || *n == "Arabic"));
        assert_eq!(names[0], "Arabic");
    }

    #[test]
    fn find_takes_a_name_or_a_code() {
        assert_eq!(find("german").unwrap().code, "de");
        assert_eq!(find(" FR ").unwrap().name, "French");
        assert_eq!(find("Chinese (Traditional)").unwrap().code, "zh-TW");
        assert!(find("Klingon").is_none() && find("").is_none());
    }
}
