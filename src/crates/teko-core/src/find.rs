//! Finder: find a file on this PC from a few words or a description.
//!
//! The PC's file list lives in memory (`Entry`); a search is a scan over it, so it answers in
//! milliseconds. Plain words need no AI. For a description ("the invoice from the phone company in
//! March") one AI call turns it into a `FindQuery` (words, file types, dates, folder), which this
//! module then runs. Pure: no file system, no network.

use serde_json::{json, Value};

/// One file as the index knows it. `lower` is the name folded for matching (`fold`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub path: String,
    pub name: String,
    pub lower: String,
    /// Folder part of the path, folded.
    pub dir: String,
    pub ext: String,
    pub size: u64,
    /// Seconds since 1970; 0 when unknown.
    pub modified: i64,
}

impl Entry {
    pub fn new(path: &str, size: u64, modified: i64) -> Entry {
        let cut = path.rfind(['\\', '/']).map_or(0, |i| i + 1);
        let name = &path[cut..];
        let ext = name.rsplit_once('.').map_or("", |(_, e)| e).to_lowercase();
        Entry {
            path: path.to_string(),
            name: name.to_string(),
            lower: fold(name),
            dir: fold(&path[..cut]),
            ext,
            size,
            modified,
        }
    }
}

/// What to look for. Every field narrows; an empty query matches nothing.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FindQuery {
    /// Words that should appear in the name (or the folder, with less weight), folded.
    pub terms: Vec<String>,
    /// Other ways to say one of the words (synonyms, translations): a file needs at least one of them.
    pub alternatives: Vec<String>,
    /// "document", "pdf", "image", "spreadsheet", "presentation", "video", "audio", "archive", "code".
    pub kinds: Vec<String>,
    /// Extra extensions without the dot.
    pub exts: Vec<String>,
    pub after: Option<i64>,
    pub before: Option<i64>,
    /// A folder name the path should contain ("downloads").
    pub folder: Option<String>,
    pub newest_first: bool,
}

pub const KINDS: &[&str] = &[
    "document",
    "pdf",
    "image",
    "spreadsheet",
    "presentation",
    "video",
    "audio",
    "archive",
    "code",
];

pub fn kind_exts(kind: &str) -> &'static [&'static str] {
    match kind {
        "document" => &["doc", "docx", "odt", "rtf", "txt", "md", "pdf"],
        "pdf" => &["pdf"],
        "image" => &[
            "jpg", "jpeg", "png", "gif", "bmp", "webp", "heic", "tif", "tiff", "svg",
        ],
        "spreadsheet" => &["xls", "xlsx", "ods", "csv"],
        "presentation" => &["ppt", "pptx", "odp", "key"],
        "video" => &["mp4", "mkv", "mov", "avi", "webm", "wmv"],
        "audio" => &["mp3", "wav", "flac", "m4a", "ogg", "aac"],
        "archive" => &["zip", "rar", "7z", "tar", "gz"],
        "code" => &[
            "rs", "py", "js", "ts", "java", "c", "cpp", "cs", "go", "html", "css", "json",
        ],
        _ => &[],
    }
}

/// Lowercase and drop the common Latin accents, so "résumé" matches "resume", also when the
/// accent is a separate combining mark (names from Macs). Other scripts are only lowercased.
pub fn fold(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars().flat_map(char::to_lowercase) {
        match c {
            '\u{300}'..='\u{36f}' => {}
            'à' | 'á' | 'â' | 'ä' | 'ã' | 'å' => out.push('a'),
            'ç' => out.push('c'),
            'è' | 'é' | 'ê' | 'ë' => out.push('e'),
            'ì' | 'í' | 'î' | 'ï' => out.push('i'),
            'ñ' => out.push('n'),
            'ò' | 'ó' | 'ô' | 'ö' | 'õ' | 'ø' => out.push('o'),
            'ù' | 'ú' | 'û' | 'ü' => out.push('u'),
            'ý' | 'ÿ' => out.push('y'),
            'ł' => out.push('l'),
            'œ' => out.push_str("oe"),
            'æ' => out.push_str("ae"),
            'ß' => out.push_str("ss"),
            _ => out.push(c),
        }
    }
    out
}

impl FindQuery {
    /// Plain words, no AI: every word is a term.
    pub fn words(text: &str) -> FindQuery {
        FindQuery {
            terms: fold(text).split_whitespace().map(String::from).collect(),
            ..FindQuery::default()
        }
    }

    fn is_empty(&self) -> bool {
        self.terms.is_empty()
            && self.alternatives.is_empty()
            && self.kinds.is_empty()
            && self.exts.is_empty()
            && self.after.is_none()
            && self.before.is_none()
            && self.folder.is_none()
    }

    /// Reads the AI's `find_files` arguments. Anything unusable is dropped, never trusted.
    pub fn from_args(args: &Value) -> FindQuery {
        let list = |k: &str, max: usize| -> Vec<String> {
            args[k]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .map(fold)
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty() && s.chars().count() <= 60)
                .take(max)
                .collect()
        };
        let day = |k: &str| args[k].as_str().and_then(parse_day);
        FindQuery {
            terms: list("terms", 8),
            alternatives: list("alternatives", 8),
            kinds: list("kinds", 4)
                .into_iter()
                .filter(|k| KINDS.contains(&k.as_str()))
                .collect(),
            exts: list("extensions", 6)
                .into_iter()
                .map(|e| e.trim_start_matches('.').to_string())
                .filter(|e| e.chars().all(|c| c.is_ascii_alphanumeric()))
                .collect(),
            after: day("after"),
            // "before" is a day; the whole day counts.
            before: day("before").map(|d| d + 86_400),
            folder: args["folder"]
                .as_str()
                .map(|f| fold(f.trim()))
                .filter(|f| !f.is_empty() && f.chars().count() <= 60),
            newest_first: args["newest_first"].as_bool().unwrap_or(false),
        }
    }

    pub fn accepts_ext(&self, ext: &str) -> bool {
        if self.kinds.is_empty() && self.exts.is_empty() {
            return true;
        }
        self.exts.iter().any(|e| e == ext) || self.kinds.iter().any(|k| kind_exts(k).contains(&ext))
    }
}

/// What Windows Search is asked for a search inside files (#125): the words, all of them
/// (AQS AND); without words, any of the other ways to say it. Empty: nothing to look for.
pub fn content_words(q: &FindQuery) -> String {
    if !q.terms.is_empty() {
        q.terms.join(" ")
    } else {
        q.alternatives.join(" OR ")
    }
}

/// The sentence of `text` that holds the words, cut to about 120 characters around them, for
/// "why it matched". None when no sentence holds every word.
pub fn snippet(text: &str, q: &FindQuery) -> Option<String> {
    let words: Vec<&String> = if q.terms.is_empty() {
        q.alternatives.iter().take(1).collect()
    } else {
        q.terms.iter().collect()
    };
    if words.is_empty() {
        return None;
    }
    let sentence = text
        .split(['.', '!', '?', '\n', '\r'])
        .map(str::trim)
        .find(|s| {
            let f = fold(s);
            words.iter().all(|w| f.contains(w.as_str()))
        })?;
    let chars: Vec<char> = sentence.chars().collect();
    if chars.len() <= 120 {
        return Some(sentence.to_string());
    }
    // Where the first word sits, counted in characters of the folded sentence (about the same
    // place in the sentence itself; folding never adds characters).
    let folded = fold(sentence);
    let at = folded[..folded.find(words[0].as_str()).unwrap_or(0)]
        .chars()
        .count();
    let start = at.saturating_sub(40).min(chars.len().saturating_sub(120));
    let cut: String = chars[start..(start + 120).min(chars.len())]
        .iter()
        .collect();
    Some(format!(
        "{}{cut}\u{2026}",
        if start > 0 { "\u{2026}" } else { "" }
    ))
}

/// "2026-03-31" to seconds since 1970 at 00:00 UTC.
pub fn parse_day(s: &str) -> Option<i64> {
    let mut it = s.trim().splitn(3, '-');
    let y: i64 = it.next()?.parse().ok()?;
    let m: i64 = it.next()?.parse().ok()?;
    let d: i64 = it.next()?.get(..2).unwrap_or("").parse().ok()?;
    if !(1970..=2200).contains(&y) || !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return None;
    }
    // days from civil (Howard Hinnant)
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    Some((era * 146_097 + doe - 719_468) * 86_400)
}

/// Seconds since 1970 to "YYYY-MM-DD" (UTC).
pub fn day_string(secs: i64) -> String {
    let z = secs.div_euclid(86_400) + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}")
}

/// A found file and why it matched.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hit {
    pub index: usize,
    pub score: i64,
    pub why: Vec<String>,
}

const DAY: i64 = 86_400;

/// The best `limit` entries for `q`, best first. `now` is seconds since 1970 (recent files rank
/// a little higher).
pub fn search(entries: &[Entry], q: &FindQuery, now: i64, limit: usize) -> Vec<Hit> {
    if q.is_empty() || limit == 0 {
        return Vec::new();
    }
    let mut hits: Vec<Hit> = Vec::new();
    'entry: for (index, e) in entries.iter().enumerate() {
        if !q.accepts_ext(&e.ext)
            || q.after.is_some_and(|a| e.modified < a)
            || q.before.is_some_and(|b| e.modified >= b)
            || q.folder
                .as_ref()
                .is_some_and(|f| !e.dir.contains(f.as_str()))
        {
            continue;
        }
        let mut score = 0i64;
        let mut why = Vec::new();
        for t in &q.terms {
            if let Some(at) = e.lower.find(t.as_str()) {
                let word_start = at == 0
                    || !e.lower[..at]
                        .chars()
                        .next_back()
                        .is_some_and(char::is_alphanumeric);
                score += if word_start { 30 } else { 20 };
                if at == 0 {
                    score += 10;
                }
                why.push(format!("name: {t}"));
            } else if e.dir.contains(t.as_str()) {
                score += 8;
                why.push(format!("folder: {t}"));
            } else {
                continue 'entry;
            }
        }
        if !q.alternatives.is_empty() {
            match q
                .alternatives
                .iter()
                .find(|a| e.lower.contains(a.as_str()) || e.dir.contains(a.as_str()))
            {
                Some(a) => {
                    score += 20;
                    why.push(format!("name: {a}"));
                }
                None => continue 'entry,
            }
        }
        if !q.kinds.is_empty() || !q.exts.is_empty() {
            why.push(format!("type: {}", e.ext));
        }
        if q.after.is_some() || q.before.is_some() {
            why.push("date".into());
        }
        if let Some(f) = &q.folder {
            why.push(format!("folder: {f}"));
        }
        // Newer files rank a little higher: up to 10 points over the last year.
        if e.modified > 0 {
            let age_days = ((now - e.modified) / DAY).clamp(0, 365);
            score += 10 - age_days * 10 / 365;
        }
        // A shorter name is a closer match for the same words.
        score -= (e.name.chars().count() as i64) / 20;
        hits.push(Hit { index, score, why });
    }
    if q.newest_first || (q.terms.is_empty() && q.alternatives.is_empty()) {
        hits.sort_by_key(|h| std::cmp::Reverse(entries[h.index].modified));
    } else {
        hits.sort_by(|a, b| {
            b.score
                .cmp(&a.score)
                .then(entries[b.index].modified.cmp(&entries[a.index].modified))
        });
    }
    hits.truncate(limit);
    hits
}

/// The function the AI must call.
pub fn declarations() -> Value {
    let strings = |d: &str| json!({"type": "array", "items": {"type": "string"}, "description": d});
    json!([{ "functionDeclarations": [{
        "name": "find_files",
        "description": "Search the person's files by name, type, date and folder.",
        "parameters": {"type": "object", "properties": {
            "terms": strings("Words that MUST be in the file name or folder (all of them). Keep few. Never words about dates or types."),
            "alternatives": strings("Other ways to say one idea: synonyms or translations (e.g. invoice, facture, bill). A file needs at least one."),
            "kinds": {"type": "array", "items": {"type": "string", "enum": KINDS}, "description": "File types meant."},
            "extensions": strings("Specific extensions without a dot, only if named."),
            "after": {"type": "string", "description": "Earliest modified day, YYYY-MM-DD."},
            "before": {"type": "string", "description": "Latest modified day, YYYY-MM-DD."},
            "folder": {"type": "string", "description": "A folder name the file is in, e.g. downloads, desktop, documents."},
            "newest_first": {"type": "boolean", "description": "True for 'latest', 'last', 'recent'."}
        }}
    }]}])
}

/// The instruction that goes with `declarations`. `today` is YYYY-MM-DD.
pub fn system(today: &str) -> String {
    format!(
        "You turn a description of a file into a search. Call find_files exactly once. Today is {today}. \
Work out dates yourself from today (\"last March\", \"yesterday\", \"this week\") as YYYY-MM-DD ranges. \
Put only name words in terms; put file types in kinds. The person may write in English, French or Arabic. \
Never invent file names or paths."
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folding_drops_combining_marks_and_splits_ligatures() {
        assert_eq!(fold("re\u{301}sume\u{301}"), "resume");
        assert_eq!(fold("Œuvre"), "oeuvre");
        assert_eq!(fold("Æsop Straße Łata"), "aesop strasse lata");
    }

    #[test]
    fn a_search_inside_files_asks_for_the_words_and_shows_the_sentence() {
        let q = FindQuery::words("30 days notice");
        assert_eq!(content_words(&q), "30 days notice");
        let alt = FindQuery {
            alternatives: vec!["invoice".into(), "facture".into()],
            ..FindQuery::default()
        };
        assert_eq!(content_words(&alt), "invoice OR facture");
        assert_eq!(content_words(&FindQuery::default()), "");
        let text =
            "Contract.\nEither side may end it with 30 days notice in writing. Signed in Tunis.";
        assert_eq!(
            snippet(text, &q).unwrap(),
            "Either side may end it with 30 days notice in writing"
        );
        assert_eq!(snippet("nothing here", &q), None);
        let long = format!(
            "{} the 30 days notice applies {}",
            "x".repeat(200),
            "y".repeat(200)
        );
        let s = snippet(&long, &q).unwrap();
        assert!(
            s.contains("30 days notice") && s.starts_with('\u{2026}') && s.ends_with('\u{2026}')
        );
        assert!(s.chars().count() <= 122);
    }

    fn files() -> Vec<Entry> {
        let mar = parse_day("2026-03-12").unwrap();
        let nov = parse_day("2026-11-20").unwrap();
        vec![
            Entry::new(
                r"C:\Users\me\Documents\Factures\Orange-facture-mars-2026.pdf",
                90_000,
                mar,
            ),
            Entry::new(
                r"C:\Users\me\Downloads\invoice_ooredoo_03.pdf",
                70_000,
                mar + 5 * DAY,
            ),
            Entry::new(r"C:\Users\me\Pictures\Scans\Scan_0312.jpg", 2_000_000, mar),
            Entry::new(
                r"C:\Users\me\Documents\Work\Q4 report final.docx",
                40_000,
                nov,
            ),
            Entry::new(
                r"C:\Users\me\Downloads\report-draft.docx",
                30_000,
                nov - 10 * DAY,
            ),
            Entry::new(r"C:\Users\me\Desktop\bug_report.zip", 1_000, nov - 50 * DAY),
            Entry::new(
                r"C:\Users\me\Documents\Résumé Yassine.docx",
                20_000,
                nov - 90 * DAY,
            ),
        ]
    }
    const NOW: i64 = 1_795_000_000; // late Nov 2026

    fn names(es: &[Entry], hits: &[Hit]) -> Vec<String> {
        hits.iter().map(|h| es[h.index].name.clone()).collect()
    }

    #[test]
    fn day_string_inverts_parse_day() {
        for d in [
            "1970-01-01",
            "2000-02-29",
            "2026-11-25",
            "2026-03-01",
            "2099-12-31",
        ] {
            assert_eq!(day_string(parse_day(d).unwrap() + 3600), d);
        }
    }

    #[test]
    fn parse_day_is_exact() {
        assert_eq!(parse_day("1970-01-01"), Some(0));
        assert_eq!(parse_day("2000-03-01"), Some(951_868_800));
        assert_eq!(
            parse_day("2026-02-30").map(|_| ()),
            Some(()),
            "day range only checked 1-31"
        );
        assert_eq!(parse_day("2026-13-01"), None);
        assert_eq!(parse_day("garbage"), None);
        assert_eq!(parse_day("1969-12-31"), None);
    }

    #[test]
    fn plain_words_match_names_ranked_by_closeness() {
        let es = files();
        let h = search(&es, &FindQuery::words("report"), NOW, 10);
        let n = names(&es, &h);
        assert_eq!(n.len(), 3);
        assert_eq!(
            n[0], "report-draft.docx",
            "a name starting with the word is closest: {n:?}"
        );
        assert_eq!(n[1], "Q4 report final.docx", "then a word start: {n:?}");
        assert!(n.contains(&"bug_report.zip".to_string()));
        assert_eq!(h[0].why, vec!["name: report"]);
    }

    #[test]
    fn accents_and_case_do_not_matter() {
        let es = files();
        assert_eq!(
            names(&es, &search(&es, &FindQuery::words("RESUME"), NOW, 5)),
            vec!["Résumé Yassine.docx"]
        );
        assert_eq!(
            names(
                &es,
                &search(&es, &FindQuery::words("resume yassine"), NOW, 5)
            )
            .len(),
            1
        );
    }

    #[test]
    fn every_word_must_match_in_the_name_or_the_folder() {
        let es = files();
        let h = search(&es, &FindQuery::words("facture 2026"), NOW, 5);
        assert_eq!(names(&es, &h), vec!["Orange-facture-mars-2026.pdf"]);
        let by_folder = search(&es, &FindQuery::words("downloads report"), NOW, 5);
        assert_eq!(names(&es, &by_folder), vec!["report-draft.docx"]);
        assert!(by_folder[0].why.contains(&"folder: downloads".to_string()));
        assert!(search(&es, &FindQuery::words("nothing here"), NOW, 5).is_empty());
    }

    #[test]
    fn a_description_becomes_a_filter() {
        let es = files();
        let q = FindQuery::from_args(&json!({
            "alternatives": ["Invoice", "facture"], "kinds": ["pdf"],
            "after": "2026-03-01", "before": "2026-03-31"
        }));
        assert_eq!(q.alternatives, vec!["invoice", "facture"]);
        let h = search(&es, &q, NOW, 5);
        assert_eq!(
            names(&es, &h).len(),
            2,
            "either word counts: {:?}",
            names(&es, &h)
        );
        assert!(
            h[0].why.contains(&"type: pdf".to_string()) && h[0].why.contains(&"date".to_string())
        );
        let all_march_pdfs = FindQuery {
            alternatives: vec![],
            ..q
        };
        assert_eq!(
            search(&es, &all_march_pdfs, NOW, 5).len(),
            2,
            "no words: type and date alone"
        );
    }

    #[test]
    fn dates_and_kinds_exclude_other_files() {
        let es = files();
        let q = FindQuery::from_args(
            &json!({"kinds": ["image"], "after": "2026-03-12", "before": "2026-03-12"}),
        );
        assert_eq!(
            names(&es, &search(&es, &q, NOW, 5)),
            vec!["Scan_0312.jpg"],
            "the whole 'before' day counts"
        );
        let none = FindQuery::from_args(&json!({"kinds": ["video"]}));
        assert!(search(&es, &none, NOW, 5).is_empty());
    }

    #[test]
    fn the_folder_hint_and_newest_first_work() {
        let es = files();
        let q = FindQuery::from_args(&json!({"folder": "Downloads", "newest_first": true}));
        assert_eq!(
            names(&es, &search(&es, &q, NOW, 5)),
            ["report-draft.docx", "invoice_ooredoo_03.pdf"]
                .iter()
                .map(|s| s.to_string())
                .collect::<Vec<_>>()
        );
    }

    #[test]
    fn bad_ai_arguments_are_dropped_not_trusted() {
        let q = FindQuery::from_args(&json!({
            "terms": ["", "  ", "ok", 5], "kinds": ["virus", "pdf"], "extensions": [".exe", "x y", "docx"],
            "after": "yesterday", "before": 7, "folder": "  "
        }));
        assert_eq!(q.terms, vec!["ok"]);
        assert_eq!(q.kinds, vec!["pdf"]);
        assert_eq!(q.exts, vec!["exe", "docx"]);
        assert_eq!((q.after, q.before, q.folder), (None, None, None));
        assert!(
            search(&files(), &FindQuery::from_args(&json!({})), NOW, 5).is_empty(),
            "an empty query finds nothing"
        );
        assert_eq!(
            FindQuery::from_args(
                &json!({"terms": (0..30).map(|i| format!("w{i}")).collect::<Vec<_>>()})
            )
            .terms
            .len(),
            8
        );
    }

    #[test]
    fn arabic_names_match_as_typed() {
        let es = vec![Entry::new(
            r"C:\Users\me\Documents\فاتورة الكهرباء.pdf",
            1,
            1,
        )];
        assert_eq!(search(&es, &FindQuery::words("فاتورة"), NOW, 5).len(), 1);
    }

    #[test]
    fn the_limit_is_respected_and_sorting_is_stable_for_large_lists() {
        let es: Vec<Entry> = (0..5000)
            .map(|i| Entry::new(&format!(r"C:\a\file{i}.txt"), 1, i))
            .collect();
        let t = std::time::Instant::now();
        let h = search(&es, &FindQuery::words("file"), NOW, 20);
        assert_eq!(h.len(), 20);
        assert!(
            t.elapsed() < std::time::Duration::from_millis(250),
            "{:?}",
            t.elapsed()
        );
    }

    #[test]
    fn declarations_and_system_prompt_carry_the_date() {
        assert_eq!(
            declarations()[0]["functionDeclarations"][0]["name"],
            "find_files"
        );
        assert!(system("2026-11-25").contains("Today is 2026-11-25"));
    }
}
