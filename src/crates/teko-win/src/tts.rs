//! Read answers aloud: Windows.Media.SpeechSynthesis voices, played with a MediaPlayer.
//!
//! Call from a worker thread, not the UI thread: synthesis blocks until the audio is ready.
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Mutex,
};
use windows::core::{Interface, HSTRING};
use windows::Foundation::TypedEventHandler;
use windows::Media::Core::{MediaSource, SpeechCue};
use windows::Media::Playback::MediaPlayer;
use windows::Media::SpeechSynthesis::{SpeechSynthesisStream, SpeechSynthesizer, VoiceInformation};
use windows::Storage::Streams::{DataReader, DataWriter, InMemoryRandomAccessStream};
use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};

pub type Result<T> = windows::core::Result<T>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Voice {
    pub id: String,
    pub name: String,
    /// BCP-47 tag, e.g. "fr-FR".
    pub lang: String,
}

/// A request exists before capture or synthesis, so Esc also cancels pending work.
#[derive(Clone, Default)]
pub struct Speech {
    cancelled: Arc<AtomicBool>,
    finished: Arc<AtomicBool>,
    failed: Arc<AtomicBool>,
}

impl Speech {
    pub fn cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Acquire)
    }
    pub fn finished(&self) -> bool {
        self.finished.load(Ordering::Acquire)
    }
    pub fn failed(&self) -> bool {
        self.failed.load(Ordering::Acquire)
    }
    /// The last clip of a provider voice has played.
    pub fn mark_finished(&self) {
        self.finished.store(true, Ordering::Release);
    }
    /// Reading stopped because a clip could not be played.
    pub fn mark_failed(&self) {
        self.failed.store(true, Ordering::Release);
        self.finished.store(true, Ordering::Release);
    }
}

struct Playback {
    speech: Speech,
    player: Option<MediaPlayer>,
    /// A streamed provider voice, stopped with everything else.
    pcm: Option<crate::pcm::PcmPlayer>,
}
static PLAYER: Mutex<Option<Playback>> = Mutex::new(None);

/// Supersedes both pending synthesis and current playback.
pub fn begin() -> Speech {
    let speech = Speech::default();
    let old = PLAYER
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .replace(Playback {
            speech: speech.clone(),
            player: None,
            pcm: None,
        });
    cancel(old);
    speech
}

fn cancel(old: Option<Playback>) {
    if let Some(old) = old {
        old.speech.cancelled.store(true, Ordering::Release);
        if let Some(p) = old.player {
            let _ = p.Pause();
            let _ = p.Close();
        }
        if let Some(p) = old.pcm {
            p.stop();
        }
    }
}

fn rate(speed: f64) -> Result<f64> {
    if speed.is_finite() && (0.5..=2.0).contains(&speed) {
        Ok(speed)
    } else {
        Err(windows::core::Error::from_hresult(
            windows::Win32::Foundation::E_INVALIDARG,
        ))
    }
}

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

fn synth(
    text: &str,
    wanted: Option<&str>,
    lang: &str,
    speed: f64,
    marks: bool,
) -> Result<SpeechSynthesisStream> {
    com();
    let speed = rate(speed)?;
    let s = SpeechSynthesizer::new()?;
    s.Options()?.SetSpeakingRate(speed)?;
    if marks {
        s.Options()?.SetIncludeWordBoundaryMetadata(true)?;
    }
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
    let stream = synth(text, voice, lang, 1.0, false)?;
    let size = stream.Size()? as u32;
    let r = DataReader::CreateDataReader(&stream.GetInputStreamAt(0)?)?;
    let got = r.LoadAsync(size)?.get()?;
    let mut buf = vec![0; got as usize];
    r.ReadBytes(&mut buf)?;
    Ok(buf)
}

/// Stops anything playing, then speaks `text`. Returns once playback has started.
pub fn speak(text: &str, voice: Option<&str>, lang: &str) -> Result<()> {
    speak_with_rate(&begin(), text, voice, lang, 1.0)
}

/// Synthesis stays off the UI thread. A cancelled request can never start late playback.
pub fn speak_with_rate(
    speech: &Speech,
    text: &str,
    voice: Option<&str>,
    lang: &str,
    speed: f64,
) -> Result<()> {
    speak_marked(speech, text, voice, lang, speed).map(|_| ())
}

/// Each word's start as (milliseconds into the audio, UTF-16 offset in the text).
fn word_marks(stream: &SpeechSynthesisStream) -> Vec<(u64, usize)> {
    let mut out = Vec::new();
    let Ok(tracks) = stream.TimedMetadataTracks() else {
        return out;
    };
    for track in tracks {
        let Ok(cues) = track.Cues() else { continue };
        for cue in cues {
            let Ok(cue) = cue.cast::<SpeechCue>() else {
                continue;
            };
            let at = cue.StartPositionInInput().and_then(|r| r.Value());
            if let (Ok(start), Ok(at)) = (cue.StartTime(), at) {
                out.push(((start.Duration / 10_000).max(0) as u64, at.max(0) as usize));
            }
        }
    }
    out
}

/// Like `speak_with_rate`, and returns the voice's word marks (empty when the voice has none).
pub fn speak_marked(
    speech: &Speech,
    text: &str,
    voice: Option<&str>,
    lang: &str,
    speed: f64,
) -> Result<Vec<(u64, usize)>> {
    if speech.cancelled() {
        return Ok(Vec::new());
    }
    let stream = synth(text, voice, lang, speed, true)?;
    if speech.cancelled() {
        return Ok(Vec::new());
    }
    let marks = word_marks(&stream);
    let player = MediaPlayer::new()?;
    let finished = speech.finished.clone();
    player.MediaEnded(&TypedEventHandler::new(move |_, _| {
        finished.store(true, Ordering::Release);
        Ok(())
    }))?;
    let finished = speech.finished.clone();
    let failed = speech.failed.clone();
    player.MediaFailed(&TypedEventHandler::new(move |_, _| {
        failed.store(true, Ordering::Release);
        finished.store(true, Ordering::Release);
        Ok(())
    }))?;
    player.SetSource(&MediaSource::CreateFromStream(
        &stream,
        &stream.ContentType()?,
    )?)?;
    let mut current = PLAYER.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(current) = current
        .as_mut()
        .filter(|p| Arc::ptr_eq(&p.speech.cancelled, &speech.cancelled))
    {
        if !speech.cancelled() {
            player.Play()?;
            current.player = Some(player);
        }
    }
    Ok(marks)
}

/// How far the Windows voice now playing has got, in milliseconds. None when none plays.
pub fn position_ms() -> Option<u64> {
    let current = PLAYER.lock().unwrap_or_else(|e| e.into_inner());
    let player = current.as_ref()?.player.as_ref()?;
    let at = player.PlaybackSession().ok()?.Position().ok()?;
    Some((at.Duration / 10_000).max(0) as u64)
}

/// Samples the streamed provider voice now playing has played. None when none plays.
pub fn pcm_played() -> Option<u64> {
    let current = PLAYER.lock().unwrap_or_else(|e| e.into_inner());
    Some(current.as_ref()?.pcm.as_ref()?.played())
}

/// Plays one WAV clip (a provider's voice) at `speed` and `volume` (0.0 to 1.0), and returns when
/// it has ended, failed, or `speech` was cancelled. Call once per clip, in order, from a worker
/// thread; `speech` stays unfinished between clips (the caller marks it finished after the last).
pub fn play_wav(speech: &Speech, wav: &[u8], speed: f64, volume: f64) -> Result<()> {
    com();
    if speech.cancelled() {
        return Ok(());
    }
    let speed = rate(speed)?;
    let stream = InMemoryRandomAccessStream::new()?;
    let writer = DataWriter::CreateDataWriter(&stream)?;
    writer.WriteBytes(wav)?;
    writer.StoreAsync()?.get()?;
    writer.DetachStream()?;
    stream.Seek(0)?;
    let player = MediaPlayer::new()?;
    player.CommandManager()?.SetIsEnabled(false)?;
    let ended = Arc::new(AtomicBool::new(false));
    let failed = Arc::new(AtomicBool::new(false));
    let e = ended.clone();
    player.MediaEnded(&TypedEventHandler::new(move |_, _| {
        e.store(true, Ordering::Release);
        Ok(())
    }))?;
    let (e, f) = (ended.clone(), failed.clone());
    player.MediaFailed(&TypedEventHandler::new(move |_, _| {
        f.store(true, Ordering::Release);
        e.store(true, Ordering::Release);
        Ok(())
    }))?;
    player.SetSource(&MediaSource::CreateFromStream(
        &stream,
        &HSTRING::from("audio/wav"),
    )?)?;
    player.SetVolume(volume.clamp(0.0, 1.0))?;
    if let Ok(session) = player.PlaybackSession() {
        let _ = session.SetPlaybackRate(speed);
    }
    {
        let mut current = PLAYER.lock().unwrap_or_else(|e| e.into_inner());
        let Some(current) = current
            .as_mut()
            .filter(|p| Arc::ptr_eq(&p.speech.cancelled, &speech.cancelled))
        else {
            return Ok(()); // superseded by a newer request
        };
        if speech.cancelled() {
            return Ok(());
        }
        if let Some(old) = current.player.take() {
            let _ = old.Close();
        }
        player.Play()?;
        current.player = Some(player.clone());
    }
    while !ended.load(Ordering::Acquire) && !speech.cancelled() {
        std::thread::sleep(std::time::Duration::from_millis(15));
    }
    if failed.load(Ordering::Acquire) {
        return Err(windows::core::Error::from_hresult(
            windows::Win32::Foundation::E_FAIL,
        ));
    }
    Ok(())
}

/// Opens a live output for a streamed voice (`rate` Hz, 16-bit mono). Feed it with `write`, say
/// `end` after the last bytes. Stopped by `stop()` and by a newer `begin()` like any speech.
/// None when `speech` was superseded or the device would not open.
pub fn start_pcm(speech: &Speech, rate: u32) -> Option<crate::pcm::PcmPlayer> {
    let mut current = PLAYER.lock().unwrap_or_else(|e| e.into_inner());
    let current = current
        .as_mut()
        .filter(|p| Arc::ptr_eq(&p.speech.cancelled, &speech.cancelled))?;
    if speech.cancelled() {
        return None;
    }
    let player = crate::pcm::PcmPlayer::start(rate).ok()?;
    if let Some(old) = current.pcm.replace(player.clone()) {
        old.stop();
    }
    Some(player)
}

/// Stops pending synthesis as well as playback. No-op when nothing plays.
pub fn stop() {
    let old = PLAYER.lock().unwrap_or_else(|e| e.into_inner()).take();
    cancel(old);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_windows_voice_marks_each_word() {
        let stream = match synth("Press Esc to stop.", None, "en", 1.0, true) {
            Ok(s) => s,
            Err(_) => return, // no voice installed on this machine
        };
        let marks = word_marks(&stream);
        let at: Vec<usize> = marks.iter().map(|m| m.1).collect();
        assert_eq!(at, vec![0, 6, 10, 13], "{marks:?}");
        assert!(marks.windows(2).all(|w| w[0].0 < w[1].0), "{marks:?}");
    }

    #[test]
    fn a_wav_clip_plays_to_the_end_and_a_cancelled_one_returns_at_once() {
        let wav = include_bytes!("../assets/sfx/tick.wav");
        let speech = begin();
        let t0 = std::time::Instant::now();
        play_wav(&speech, wav, 1.0, 0.0).unwrap(); // silent: this checks the path, not the sound
        assert!(
            t0.elapsed() < std::time::Duration::from_secs(3),
            "{:?}",
            t0.elapsed()
        );
        let cancelled = begin();
        stop();
        assert!(cancelled.cancelled());
        let t0 = std::time::Instant::now();
        play_wav(&cancelled, wav, 1.0, 0.0).unwrap();
        assert!(t0.elapsed() < std::time::Duration::from_millis(200));
        assert!(
            play_wav(&begin(), wav, 5.0, 0.0).is_err(),
            "speed outside 0.5-2.0 is refused"
        );
        stop();
    }

    #[test]
    fn speaking_rate_bounds() {
        for speed in [0.5, 1.0, 2.0] {
            assert_eq!(rate(speed).unwrap(), speed);
        }
        for speed in [0.49, 2.01, f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            assert!(rate(speed).is_err());
        }
    }

    #[test]
    fn pending_speech_is_cancelled_before_synthesis() {
        let speech = begin();
        stop();
        assert!(speech.cancelled());
        assert!(speak_with_rate(&speech, "Never spoken", None, "en", 1.0).is_ok());
    }

    #[test]
    fn newer_request_cancels_pending_speech() {
        let first = begin();
        let second = begin();
        assert!(first.cancelled());
        assert!(!second.cancelled());
        stop();
    }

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
