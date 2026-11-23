//! Read answers aloud: Windows.Media.SpeechSynthesis voices, played with a MediaPlayer.
//!
//! Call from a worker thread, not the UI thread: synthesis blocks until the audio is ready.
use std::sync::Mutex;
use windows::core::HSTRING;
use windows::Media::Core::MediaSource;
use windows::Media::Playback::MediaPlayer;
use windows::Media::SpeechSynthesis::{SpeechSynthesisStream, SpeechSynthesizer, VoiceInformation};
use windows::Storage::Streams::DataReader;
use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};

pub type Result<T> = windows::core::Result<T>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Voice {
    pub id: String,
    pub name: String,
    /// BCP-47 tag, e.g. "fr-FR".
    pub lang: String,
}

/// The one voice playing now. Kept alive here, because dropping the player stops the sound.
static PLAYER: Mutex<Option<MediaPlayer>> = Mutex::new(None);

fn com() {
    // S_FALSE or RPC_E_CHANGED_MODE (already an STA) are both fine for WinRT calls.
    let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
}

fn voice(v: &VoiceInformation) -> Result<Voice> {
    Ok(Voice {
        id: v.Id()?.to_string(),
        name: v.DisplayName()?.to_string(),
        lang: v.Language()?.to_string(),
    })
}

pub fn list_voices() -> Result<Vec<Voice>> {
    com();
    SpeechSynthesizer::AllVoices()?
        .into_iter()
        .map(|v| voice(&v))
        .collect()
}

/// The chosen voice if it is installed, else the first voice for `lang` ("fr" matches "fr-FR"),
/// else None (the system default voice).
pub fn pick_voice<'a>(voices: &'a [Voice], wanted: Option<&str>, lang: &str) -> Option<&'a Voice> {
    let base = |l: &str| {
        l.split(['-', '_'])
            .next()
            .unwrap_or("")
            .to_ascii_lowercase()
    };
    let want = base(lang);
    wanted
        .and_then(|id| voices.iter().find(|v| v.id == id))
        .or_else(|| (!want.is_empty()).then(|| voices.iter().find(|v| base(&v.lang) == want))?)
}

fn synth(text: &str, wanted: Option<&str>, lang: &str) -> Result<SpeechSynthesisStream> {
    com();
    let s = SpeechSynthesizer::new()?;
    let all: Vec<VoiceInformation> = SpeechSynthesizer::AllVoices()?.into_iter().collect();
    let voices = all.iter().map(voice).collect::<Result<Vec<_>>>()?;
    if let Some(v) = pick_voice(&voices, wanted, lang) {
        let i = voices.iter().position(|x| std::ptr::eq(x, v)).unwrap_or(0);
        s.SetVoice(&all[i])?;
    }
    s.SynthesizeTextToStreamAsync(&HSTRING::from(text))?.get()
}

/// The spoken text as audio bytes (a WAV stream), without playing it.
pub fn synthesize(text: &str, voice: Option<&str>, lang: &str) -> Result<Vec<u8>> {
    let stream = synth(text, voice, lang)?;
    let size = stream.Size()? as u32;
    let r = DataReader::CreateDataReader(&stream.GetInputStreamAt(0)?)?;
    let got = r.LoadAsync(size)?.get()?;
    let mut buf = vec![0; got as usize];
    r.ReadBytes(&mut buf)?;
    Ok(buf)
}

/// Stops anything playing, then speaks `text`. Returns once playback has started.
pub fn speak(text: &str, voice: Option<&str>, lang: &str) -> Result<()> {
    stop();
    let stream = synth(text, voice, lang)?;
    let player = MediaPlayer::new()?;
    player.SetSource(&MediaSource::CreateFromStream(
        &stream,
        &stream.ContentType()?,
    )?)?;
    player.Play()?;
    *PLAYER.lock().unwrap_or_else(|e| e.into_inner()) = Some(player);
    Ok(())
}

/// Stops speech (Esc, or a new summon). No-op when nothing plays.
pub fn stop() {
    if let Some(p) = PLAYER.lock().unwrap_or_else(|e| e.into_inner()).take() {
        let _ = p.Pause();
        let _ = p.Close();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(id: &str, lang: &str) -> Voice {
        Voice {
            id: id.into(),
            name: id.into(),
            lang: lang.into(),
        }
    }

    #[test]
    fn pick_prefers_chosen_then_language_then_default() {
        let vs = [v("en1", "en-US"), v("fr1", "fr-FR"), v("ar1", "ar-SA")];
        assert_eq!(pick_voice(&vs, Some("ar1"), "fr").unwrap().id, "ar1");
        assert_eq!(pick_voice(&vs, Some("gone"), "fr").unwrap().id, "fr1");
        assert_eq!(pick_voice(&vs, None, "FR-ca").unwrap().id, "fr1");
        assert_eq!(pick_voice(&vs, None, "ar").unwrap().id, "ar1");
        assert!(pick_voice(&vs, None, "de").is_none());
        assert!(pick_voice(&vs, None, "").is_none());
    }

    #[test]
    fn list_voices_is_not_empty() {
        let vs = list_voices().unwrap();
        println!("{vs:?}");
        assert!(!vs.is_empty());
        assert!(vs.iter().all(|v| !v.id.is_empty() && !v.lang.is_empty()));
    }

    #[test]
    fn synthesize_gives_wav_audio() {
        let b = synthesize("Hello from Teko.", None, "en").unwrap();
        assert!(b.len() > 10_000, "{} bytes", b.len());
        assert_eq!(&b[0..4], b"RIFF");
    }

    /// Run by hand: `cargo test -p teko-win speaks_then_stops -- --ignored`.
    #[test]
    #[ignore = "plays sound on the speakers"]
    fn speaks_then_stops() {
        speak(
            "Teko can read answers aloud. This sentence is cut short.",
            None,
            "en",
        )
        .unwrap();
        std::thread::sleep(std::time::Duration::from_millis(1500));
        stop();
        assert!(PLAYER.lock().unwrap().is_none());
    }

    #[test]
    fn stop_without_speech_is_a_no_op() {
        stop();
        stop();
    }
}
