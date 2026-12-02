//! Pebble's sound effects: short WAV files built into the program, played through pooled
//! MediaPlayers so a tick has no start-up delay and never waits for the one before it.
use std::collections::HashMap;
use std::sync::Mutex;

use teko_core::sfx::Sfx;
use windows::core::HSTRING;
use windows::Media::Core::MediaSource;
use windows::Media::Playback::MediaPlayer;
use windows::Storage::Streams::{DataWriter, InMemoryRandomAccessStream};
use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};

pub fn bytes(s: Sfx) -> &'static [u8] {
    match s {
        Sfx::Fly => include_bytes!("../assets/sfx/fly.wav"),
        Sfx::Bloom => include_bytes!("../assets/sfx/bloom.wav"),
        Sfx::Tick => include_bytes!("../assets/sfx/tick.wav"),
        Sfx::Pick => include_bytes!("../assets/sfx/pick.wav"),
        Sfx::Answer => include_bytes!("../assets/sfx/answer.wav"),
        Sfx::Replace => include_bytes!("../assets/sfx/replace.wav"),
        Sfx::Copy => include_bytes!("../assets/sfx/copy.wav"),
        Sfx::Oops => include_bytes!("../assets/sfx/oops.wav"),
        Sfx::Fold => include_bytes!("../assets/sfx/fold.wav"),
        Sfx::RecOn => include_bytes!("../assets/sfx/rec_on.wav"),
        Sfx::RecOff => include_bytes!("../assets/sfx/rec_off.wav"),
        Sfx::SpeakOn => include_bytes!("../assets/sfx/speak_on.wav"),
        Sfx::SpeakOff => include_bytes!("../assets/sfx/speak_off.wav"),
        Sfx::Shutter => include_bytes!("../assets/sfx/shutter.wav"),
        Sfx::Send => include_bytes!("../assets/sfx/send.wav"),
        Sfx::Receive => include_bytes!("../assets/sfx/receive.wav"),
        Sfx::ListenStart => include_bytes!("../assets/sfx/listen_start.wav"),
        Sfx::PlanReady => include_bytes!("../assets/sfx/plan_ready.wav"),
        Sfx::Step1 => include_bytes!("../assets/sfx/step_1.wav"),
        Sfx::Step2 => include_bytes!("../assets/sfx/step_2.wav"),
        Sfx::Step3 => include_bytes!("../assets/sfx/step_3.wav"),
        Sfx::Step4 => include_bytes!("../assets/sfx/step_4.wav"),
        Sfx::Step5 => include_bytes!("../assets/sfx/step_5.wav"),
        Sfx::Step6 => include_bytes!("../assets/sfx/step_6.wav"),
        Sfx::Ask => include_bytes!("../assets/sfx/ask.wav"),
        Sfx::AllDone => include_bytes!("../assets/sfx/all_done.wav"),
        Sfx::Refuse => include_bytes!("../assets/sfx/refuse.wav"),
        Sfx::Undo => include_bytes!("../assets/sfx/undo.wav"),
        Sfx::TakeOn => include_bytes!("../assets/sfx/take_on.wav"),
        Sfx::Whoosh => include_bytes!("../assets/sfx/whoosh.wav"),
        Sfx::Glass => include_bytes!("../assets/sfx/glass.wav"),
        Sfx::Key => include_bytes!("../assets/sfx/key.wav"),
        Sfx::YourTurn => include_bytes!("../assets/sfx/your_turn.wav"),
        Sfx::Pencil => include_bytes!("../assets/sfx/pencil.wav"),
        Sfx::Crisp => include_bytes!("../assets/sfx/crisp.wav"),
    }
}

static POOL: Mutex<Option<HashMap<&'static str, MediaPlayer>>> = Mutex::new(None);

/// A player for `s` that is ready to play: made once, then reused.
fn player(s: Sfx) -> windows::core::Result<MediaPlayer> {
    let mut pool = POOL.lock().unwrap_or_else(|e| e.into_inner());
    let pool = pool.get_or_insert_with(HashMap::new);
    if let Some(p) = pool.get(s.name()) {
        return Ok(p.clone());
    }
    let stream = InMemoryRandomAccessStream::new()?;
    let writer = DataWriter::CreateDataWriter(&stream)?;
    writer.WriteBytes(bytes(s))?;
    writer.StoreAsync()?.get()?;
    writer.DetachStream()?;
    stream.Seek(0)?;
    let p = MediaPlayer::new()?;
    // Not a "now playing" item: no media overlay, no hardware media keys.
    p.CommandManager()?.SetIsEnabled(false)?;
    p.SetAutoPlay(false)?;
    p.SetSource(&MediaSource::CreateFromStream(
        &stream,
        &HSTRING::from("audio/wav"),
    )?)?;
    pool.insert(s.name(), p.clone());
    Ok(p)
}

fn com() {
    let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
}

/// Plays `s` at `gain` (0.0 to 1.0) from the start, without waiting. A sound that is still
/// playing starts over. Failures are silent: a missing sound must never break an action.
pub fn play(s: Sfx, gain: f64) {
    if gain <= 0.0 {
        return;
    }
    std::thread::spawn(move || {
        com();
        let Ok(p) = player(s) else { return };
        let _ = p.SetVolume(gain.clamp(0.0, 1.0));
        if let Ok(session) = p.PlaybackSession() {
            let _ = session.SetPosition(windows::Foundation::TimeSpan { Duration: 0 });
        }
        let _ = p.Play();
    });
}

/// Builds every player now, so the first tick of the session is as quick as the rest.
pub fn warm() {
    std::thread::spawn(|| {
        com();
        for s in Sfx::ALL {
            let _ = player(s);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Wav {
        rate: u32,
        samples: Vec<i16>,
    }

    fn parse(b: &[u8]) -> Wav {
        assert_eq!(&b[..4], b"RIFF");
        assert_eq!(&b[8..16], b"WAVEfmt ");
        let format = u16::from_le_bytes([b[20], b[21]]);
        let channels = u16::from_le_bytes([b[22], b[23]]);
        let rate = u32::from_le_bytes(b[24..28].try_into().unwrap());
        let bits = u16::from_le_bytes([b[34], b[35]]);
        assert_eq!((format, channels, bits), (1, 1, 16), "mono 16-bit PCM");
        assert_eq!(&b[36..40], b"data");
        let len = u32::from_le_bytes(b[40..44].try_into().unwrap()) as usize;
        assert_eq!(b.len(), 44 + len, "no trailing bytes");
        let samples = b[44..]
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| i16::from_le_bytes(*c))
            .collect();
        Wav { rate, samples }
    }

    #[test]
    fn every_effect_is_short_audible_unclipped_and_click_free() {
        for s in Sfx::ALL {
            let w = parse(bytes(s));
            let ms = w.samples.len() as f64 * 1000.0 / f64::from(w.rate);
            assert!((40.0..=700.0).contains(&ms), "{}: {ms} ms", s.name());
            let peak = w.samples.iter().map(|v| v.unsigned_abs()).max().unwrap();
            assert!(peak > 8_000, "{} is too quiet ({peak})", s.name());
            assert!(
                peak < 24_000,
                "{} is too loud or clipping ({peak})",
                s.name()
            );
            let rms = (w.samples.iter().map(|v| f64::from(*v).powi(2)).sum::<f64>()
                / w.samples.len() as f64)
                .sqrt();
            assert!(rms > 1_200.0, "{} has almost no body (rms {rms})", s.name());
            // starts and ends at rest, so there is no click
            let n = w.samples.len();
            assert!(
                w.samples[0].abs() < 200 && w.samples[n - 1].abs() < 200,
                "{}",
                s.name()
            );
        }
    }

    #[test]
    fn effects_are_not_all_the_same_loudness_or_length() {
        let lens: std::collections::HashSet<usize> =
            Sfx::ALL.iter().map(|s| bytes(*s).len()).collect();
        assert!(lens.len() >= 10, "sounds look duplicated: {lens:?}");
    }

    #[test]
    fn every_player_builds_and_starts_without_error_when_silent() {
        com();
        for s in Sfx::ALL {
            let p = player(s).unwrap_or_else(|e| panic!("{}: {e}", s.name()));
            p.SetVolume(0.0).unwrap();
            p.Play().unwrap_or_else(|e| panic!("{}: {e}", s.name()));
        }
    }

    #[test]
    fn a_silent_request_does_nothing() {
        play(Sfx::Tick, 0.0); // returns at once, starts no thread, plays nothing
    }
}
