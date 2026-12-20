//! Speech to text on this PC (#84): whisper.cpp, downloaded on demand so the installer stays small.
//! Pinned files with their SHA-256, the command line, and how its output is read. The app layer
//! downloads, runs and times it.

/// whisper.cpp v1.9.2 CPU build for Windows x64 (GitHub release asset, digest from the release).
pub const ENGINE_URL: &str =
    "https://github.com/ggml-org/whisper.cpp/releases/download/v1.9.2/whisper-bin-x64.zip";
pub const ENGINE_SHA256: &str = "49dcc16de826f20bd53d44f947a1ae49dfa81f86cad67a64d80820cb192d674a";
pub const ENGINE_BYTES: u64 = 8_194_445;

/// Multilingual base model, 5-bit (57 MB), pinned to one Hugging Face revision.
pub const MODEL_URL: &str = "https://huggingface.co/ggerganov/whisper.cpp/resolve/5359861c739e955e79d9a303bcbc70fb988958b1/ggml-base-q5_1.bin";
pub const MODEL_SHA256: &str = "422f1ae452ade6f30a004d7e5c6a43195e4433bc370bf23fac9cc591f01a8898";
pub const MODEL_BYTES: u64 = 59_707_625;
pub const MODEL_FILE: &str = "ggml-base-q5_1.bin";

/// The program inside the zip, relative to the engine folder.
pub const CLI: &str = "Release/whisper-cli.exe";

/// Whisper's language code for the UI language, or `auto` to let it hear which one it is.
pub fn language(ui_lang: &str) -> &'static str {
    match ui_lang.split(['-', '_']).next().unwrap_or("") {
        "en" => "en",
        "fr" => "fr",
        "es" => "es",
        "de" => "de",
        "ar" => "ar",
        "fa" => "fa",
        "tr" => "tr",
        "zh" => "zh",
        _ => "auto",
    }
}

/// Said when the person chose the engine on this PC but it is not downloaded.
pub fn missing(ui_lang: &str) -> &'static str {
    match ui_lang.split(['-', '_']).next().unwrap_or("") {
        "fr" => "Le moteur vocal local n'est pas encore téléchargé (Paramètres > Voix).",
        "es" => "El motor de voz local aún no está descargado (Ajustes > Voz).",
        "de" => {
            "Die lokale Spracherkennung ist noch nicht heruntergeladen (Einstellungen > Stimme)."
        }
        "ar" => "محرك الصوت المحلي لم يُنزَّل بعد (الإعدادات > الصوت).",
        "fa" => "موتور صدای روی این رایانه هنوز دانلود نشده است (تنظیمات > صدا).",
        "tr" => "Bu bilgisayardaki ses motoru henüz indirilmedi (Ayarlar > Ses).",
        "zh" => "本机语音引擎尚未下载（设置 > 语音）。",
        _ => "The voice engine on this PC is not downloaded yet (Settings > Voice).",
    }
}

/// whisper-cli arguments: plain text on stdout, no timestamps, no progress.
pub fn args(model: &str, wav: &str, lang: &str, threads: usize) -> Vec<String> {
    [
        "-m",
        model,
        "-f",
        wav,
        "-l",
        lang,
        "-t",
        &threads.clamp(1, 8).to_string(),
        "-nt",
        "-np",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect()
}

/// The words in whisper-cli's output: one line per segment, with markers for silence or
/// noise (`[BLANK_AUDIO]`, `(music)`, `[Music]`) dropped.
pub fn words(stdout: &str) -> String {
    stdout
        .lines()
        .map(|l| strip_markers(l.trim()))
        .filter(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

fn strip_markers(line: &str) -> String {
    let mut out = String::new();
    let mut depth = 0u32;
    for c in line.chars() {
        match c {
            '[' | '(' => depth += 1,
            ']' | ')' if depth > 0 => depth -= 1,
            _ if depth == 0 => out.push(c),
            _ => {}
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn output_lines_join_and_markers_go() {
        assert_eq!(
            words(" Open a new folder\n called invoices.\n"),
            "Open a new folder called invoices."
        );
        assert_eq!(words("[BLANK_AUDIO]\n"), "");
        assert_eq!(words(" (music) Hello [Music] there\n\n"), "Hello there");
        assert_eq!(words(""), "");
    }

    #[test]
    fn languages_map_and_unknown_is_auto() {
        assert_eq!(language("fr-FR"), "fr");
        assert_eq!(language("ar"), "ar");
        assert_eq!(language("ja"), "auto");
    }

    #[test]
    fn args_are_plain_text_and_threads_are_capped() {
        let a = args("m.bin", "a.wav", "en", 64);
        assert_eq!(
            a,
            ["-m", "m.bin", "-f", "a.wav", "-l", "en", "-t", "8", "-nt", "-np"]
        );
        assert_eq!(args("m", "w", "auto", 0)[7], "1");
    }

    #[test]
    fn pinned_hashes_look_like_sha256() {
        for h in [ENGINE_SHA256, MODEL_SHA256] {
            assert_eq!(h.len(), 64);
            assert!(h.chars().all(|c| c.is_ascii_hexdigit()));
        }
    }
}
