//! Microphone capture for hold-to-talk: WASAPI shared mode, 16 kHz mono 16-bit PCM WAV.
//!
//! WASAPI's AUTOCONVERTPCM does the format conversion and resampling from the device mix format,
//! so no resampler lives here. The `windows` crate is already a dependency; cpal would add a
//! second audio stack for one capture path.
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};
use std::thread::{self, JoinHandle};
use std::time::Duration;
use windows::core::{HRESULT, HSTRING, PWSTR};
use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
use windows::Win32::Foundation::E_ACCESSDENIED;
use windows::Win32::Media::Audio::*;
use windows::Win32::System::Com::StructuredStorage::{PropVariantClear, PropVariantToBSTR};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_ALL,
    COINIT_MULTITHREADED, STGM_READ,
};

pub const SAMPLE_RATE: u32 = 16_000;
/// Hard cap on one recording; capture stops by itself after this.
pub const MAX_SECONDS: u32 = 60;
const MAX_SAMPLES: usize = (SAMPLE_RATE * MAX_SECONDS) as usize;
/// 800 samples at 16 kHz = one level reading every 50 ms (20 Hz).
/// HRESULT_FROM_WIN32(ERROR_NOT_FOUND): no default capture endpoint, or an unknown id.
const E_NOTFOUND: HRESULT = HRESULT(0x8007_0490_u32 as i32);
const LEVEL_SAMPLES: usize = (SAMPLE_RATE / 20) as usize;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AudioError {
    /// No microphone is connected, or the chosen one is gone.
    NoMicrophone,
    /// Windows privacy settings block microphone access for desktop apps.
    Blocked,
    /// The microphone is switched off (muted) in Windows: it would record pure silence.
    Muted,
    Other(String),
}

impl std::fmt::Display for AudioError {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str(match self {
            Self::NoMicrophone => "No microphone found. Plug one in and try again.",
            Self::Blocked => "Teko can't use the microphone. Turn on microphone access in Windows Settings > Privacy.",
            Self::Muted => "Your microphone is muted in Windows. Unmute it in Settings > System > Sound > Input, or with the microphone key on your keyboard.",
            Self::Other(e) => e,
        })
    }
}

impl From<windows::core::Error> for AudioError {
    fn from(e: windows::core::Error) -> Self {
        match e.code() {
            E_NOTFOUND => Self::NoMicrophone,
            E_ACCESSDENIED => Self::Blocked,
            c if c == AUDCLNT_E_DEVICE_INVALIDATED => Self::NoMicrophone,
            _ => Self::Other(e.to_string()),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InputDevice {
    /// Pass to `Recorder::start`.
    pub id: String,
    pub name: String,
    pub is_default: bool,
}

/// 44-byte RIFF header + little-endian 16-bit mono PCM.
pub fn wav(samples: &[i16], rate: u32) -> Vec<u8> {
    let data = (samples.len() * 2) as u32;
    let mut v = Vec::with_capacity(44 + data as usize);
    v.extend_from_slice(b"RIFF");
    v.extend_from_slice(&(36 + data).to_le_bytes());
    v.extend_from_slice(b"WAVEfmt ");
    v.extend_from_slice(&16u32.to_le_bytes());
    v.extend_from_slice(&1u16.to_le_bytes()); // PCM
    v.extend_from_slice(&1u16.to_le_bytes()); // mono
    v.extend_from_slice(&rate.to_le_bytes());
    v.extend_from_slice(&(rate * 2).to_le_bytes());
    v.extend_from_slice(&2u16.to_le_bytes());
    v.extend_from_slice(&16u16.to_le_bytes());
    v.extend_from_slice(b"data");
    v.extend_from_slice(&data.to_le_bytes());
    for s in samples {
        v.extend_from_slice(&s.to_le_bytes());
    }
    v
}

/// Root mean square, 0 (silence) to 1 (full-scale square wave). Speech is typically 0.02-0.3.
pub fn rms(samples: &[i16]) -> f32 {
    if samples.is_empty() {
        return 0.0;
    }
    let sum: f64 = samples.iter().map(|&s| (s as f64).powi(2)).sum();
    ((sum / samples.len() as f64).sqrt() / 32768.0).min(1.0) as f32
}

/// Collects samples up to the cap and emits one level per `LEVEL_SAMPLES`.
struct Meter<F> {
    buf: Vec<i16>,
    since: usize,
    on_level: F,
}

impl<F: FnMut(f32, &[i16])> Meter<F> {
    fn new(on_level: F) -> Self {
        Self {
            buf: Vec::with_capacity(MAX_SAMPLES),
            since: 0,
            on_level,
        }
    }
    fn full(&self) -> bool {
        self.buf.len() >= MAX_SAMPLES
    }
    fn feed(&mut self, s: &[i16]) {
        let s = &s[..s.len().min(MAX_SAMPLES - self.buf.len())];
        self.buf.extend_from_slice(s);
        self.since += s.len();
        while self.since >= LEVEL_SAMPLES {
            let end = self.buf.len() - (self.since - LEVEL_SAMPLES);
            (self.on_level)(rms(&self.buf[end - LEVEL_SAMPLES..end]), &self.buf[..end]);
            self.since -= LEVEL_SAMPLES;
        }
    }
}

/// Runs `f` on a fresh MTA thread, so callers on an STA (the UI thread) are never affected.
fn in_mta<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> thread::Result<T> {
    thread::spawn(move || unsafe {
        let ok = CoInitializeEx(None, COINIT_MULTITHREADED).is_ok();
        let r = f();
        if ok {
            CoUninitialize();
        }
        r
    })
    .join()
}

fn take_pwstr(p: PWSTR) -> String {
    unsafe {
        let s = p.to_string().unwrap_or_default();
        CoTaskMemFree(Some(p.0 as _));
        s
    }
}

fn enumerator() -> windows::core::Result<IMMDeviceEnumerator> {
    unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }
}

/// Active capture devices. Empty when the PC has no microphone.
pub fn list_input_devices() -> Result<Vec<InputDevice>, AudioError> {
    in_mta(|| unsafe {
        let en = enumerator()?;
        let default = en
            .GetDefaultAudioEndpoint(eCapture, eConsole)
            .and_then(|d| d.GetId())
            .map(take_pwstr)
            .ok();
        let all = en.EnumAudioEndpoints(eCapture, DEVICE_STATE_ACTIVE)?;
        let mut out = Vec::new();
        for i in 0..all.GetCount()? {
            let d = all.Item(i)?;
            let id = take_pwstr(d.GetId()?);
            let mut pv = d
                .OpenPropertyStore(STGM_READ)?
                .GetValue(&PKEY_Device_FriendlyName)?;
            let name = PropVariantToBSTR(&pv)
                .map(|b| b.to_string())
                .unwrap_or_default();
            let _ = PropVariantClear(&mut pv);
            out.push(InputDevice {
                is_default: default.as_deref() == Some(id.as_str()),
                id,
                name,
            });
        }
        Ok(out)
    })
    .unwrap_or_else(|_| Err(AudioError::Other("device list crashed".into())))
}

/// Whether Windows has the microphone muted (`device` is an id from `list_input_devices`, or None
/// for the default one). None when it cannot tell: recording is then tried anyway.
pub fn input_muted(device: Option<&str>) -> Option<bool> {
    let id = device.map(str::to_owned);
    in_mta(move || unsafe {
        let en = enumerator()?;
        let d = match &id {
            Some(id) => en.GetDevice(&HSTRING::from(id.as_str()))?,
            None => en.GetDefaultAudioEndpoint(eCapture, eConsole)?,
        };
        let ep: windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume =
            d.Activate(CLSCTX_ALL, None)?;
        Ok::<bool, windows::core::Error>(ep.GetMute()?.as_bool())
    })
    .ok()?
    .ok()
}

/// The loudest sample of a WAV from `Recorder::stop` as 0..1. About 0 means the microphone sent
/// nothing at all (muted by a switch Windows does not report, or a broken device).
pub fn wav_peak(wav: &[u8]) -> f32 {
    let pcm = wav.get(44..).unwrap_or_default();
    pcm.as_chunks::<2>()
        .0
        .iter()
        .map(|b| i16::from_le_bytes(*b).unsigned_abs())
        .max()
        .map_or(0.0, |m| f32::from(m) / 32768.0)
}

/// A running capture. `stop()` returns the WAV; dropping it discards the audio.
pub struct Recorder {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<Result<Vec<i16>, AudioError>>>,
}

impl Recorder {
    /// `device`: an id from `list_input_devices`, or None for the default microphone.
    /// `on_level` gets the RMS (0..1) about 20 times a second, on the capture thread.
    /// Returns once the microphone is open, so "no mic" fails here and not at `stop()`.
    pub fn start(
        device: Option<String>,
        mut on_level: impl FnMut(f32) + Send + 'static,
    ) -> Result<Self, AudioError> {
        Self::start_with(device, move |l, _| on_level(l))
    }

    /// Like `start`, and each tick also gets every sample recorded so far (16 kHz mono), for
    /// work that needs the audio while the person is still speaking (the live transcript).
    pub fn start_with(
        device: Option<String>,
        on_level: impl FnMut(f32, &[i16]) + Send + 'static,
    ) -> Result<Self, AudioError> {
        if input_muted(device.as_deref()) == Some(true) {
            return Err(AudioError::Muted);
        }
        Self::spawn(Source::Mic(device), on_level)
    }

    /// What the PC plays (the other people in a call), through WASAPI loopback on the default
    /// speakers. While nothing plays, Windows sends no packets, so a quiet stretch is shorter
    /// than the wall clock, not silent samples.
    pub fn start_speakers(on_level: impl FnMut(f32) + Send + 'static) -> Result<Self, AudioError> {
        let mut on_level = on_level;
        Self::spawn(Source::Speakers, move |l, _| on_level(l))
    }

    fn spawn(
        source: Source,
        on_level: impl FnMut(f32, &[i16]) + Send + 'static,
    ) -> Result<Self, AudioError> {
        let stop = Arc::new(AtomicBool::new(false));
        let (tx, rx) = mpsc::channel();
        let flag = stop.clone();
        let thread = thread::spawn(move || unsafe {
            let ok = CoInitializeEx(None, COINIT_MULTITHREADED).is_ok();
            let r = capture(source, &flag, Meter::new(on_level), &tx);
            if ok {
                CoUninitialize();
            }
            r
        });
        match rx.recv() {
            Ok(Ok(())) => Ok(Self {
                stop,
                thread: Some(thread),
            }),
            Ok(Err(e)) => {
                let _ = thread.join();
                Err(e)
            }
            Err(_) => Err(AudioError::Other("capture thread crashed".into())),
        }
    }

    /// Stops and returns 16 kHz mono 16-bit WAV bytes (at most `MAX_SECONDS` long).
    pub fn stop(mut self) -> Result<Vec<u8>, AudioError> {
        self.stop.store(true, Ordering::Relaxed);
        let t = self.thread.take().expect("joined once");
        let samples = t
            .join()
            .map_err(|_| AudioError::Other("capture thread crashed".into()))??;
        Ok(wav(&samples, SAMPLE_RATE))
    }
}

impl Drop for Recorder {
    /// Tells the capture thread to stop and does not wait for it: the caller may hold a lock the
    /// level callback needs, and joining there froze the app (voice command cancelled while
    /// listening). The thread ends on its own within one buffer.
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        drop(self.thread.take());
    }
}

/// Where a recording comes from.
enum Source {
    /// A microphone id from `list_input_devices`, or None for the default one.
    Mic(Option<String>),
    /// Loopback of the default speakers.
    Speakers,
}

unsafe fn open(source: Source) -> windows::core::Result<(IAudioClient, IAudioCaptureClient)> {
    let en = enumerator()?;
    let (dev, loopback) = match source {
        // A malformed id gives E_INVALIDARG; to the user it is the same missing mic.
        Source::Mic(Some(id)) => (
            en.GetDevice(&HSTRING::from(id))
                .map_err(|_| windows::core::Error::from(E_NOTFOUND))?,
            0,
        ),
        Source::Mic(None) => (en.GetDefaultAudioEndpoint(eCapture, eConsole)?, 0),
        Source::Speakers => (
            en.GetDefaultAudioEndpoint(eRender, eConsole)?,
            AUDCLNT_STREAMFLAGS_LOOPBACK,
        ),
    };
    let client: IAudioClient = dev.Activate(CLSCTX_ALL, None)?;
    let fmt = WAVEFORMATEX {
        wFormatTag: WAVE_FORMAT_PCM as u16,
        nChannels: 1,
        nSamplesPerSec: SAMPLE_RATE,
        nAvgBytesPerSec: SAMPLE_RATE * 2,
        nBlockAlign: 2,
        wBitsPerSample: 16,
        cbSize: 0,
    };
    client.Initialize(
        AUDCLNT_SHAREMODE_SHARED,
        AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY | loopback,
        2_000_000, // 200 ms buffer, polled every 10 ms
        0,
        &fmt,
        None,
    )?;
    let cap: IAudioCaptureClient = client.GetService()?;
    client.Start()?;
    Ok((client, cap))
}

unsafe fn drain(
    cap: &IAudioCaptureClient,
    meter: &mut Meter<impl FnMut(f32, &[i16])>,
) -> windows::core::Result<()> {
    while !meter.full() && cap.GetNextPacketSize()? > 0 {
        let (mut data, mut frames, mut flags) = (std::ptr::null_mut(), 0u32, 0u32);
        cap.GetBuffer(&mut data, &mut frames, &mut flags, None, None)?;
        if flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 || data.is_null() {
            meter.feed(&vec![0; frames as usize]);
        } else {
            meter.feed(std::slice::from_raw_parts(
                data as *const i16,
                frames as usize,
            ));
        }
        cap.ReleaseBuffer(frames)?;
    }
    Ok(())
}

unsafe fn capture(
    source: Source,
    stop: &AtomicBool,
    mut meter: Meter<impl FnMut(f32, &[i16])>,
    ready: &mpsc::Sender<Result<(), AudioError>>,
) -> Result<Vec<i16>, AudioError> {
    let (client, cap) = match open(source) {
        Ok(c) => c,
        Err(e) => {
            let e = AudioError::from(e);
            let _ = ready.send(Err(e.clone()));
            return Err(e);
        }
    };
    let _ = ready.send(Ok(()));
    let mut failed: Option<HRESULT> = None;
    while !stop.load(Ordering::Relaxed) && !meter.full() {
        thread::sleep(Duration::from_millis(10));
        if let Err(e) = drain(&cap, &mut meter) {
            failed = Some(e.code());
            break;
        }
    }
    let _ = client.Stop();
    // A mic unplugged mid-sentence keeps what was said; only an empty recording is an error.
    match failed {
        Some(code) if meter.buf.is_empty() => Err(windows::core::Error::from(code).into()),
        _ => Ok(meter.buf),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn u32_at(b: &[u8], i: usize) -> u32 {
        u32::from_le_bytes(b[i..i + 4].try_into().unwrap())
    }
    fn u16_at(b: &[u8], i: usize) -> u16 {
        u16::from_le_bytes(b[i..i + 2].try_into().unwrap())
    }

    #[test]
    fn wav_header_is_16k_mono_16bit() {
        let w = wav(&[1, -2, i16::MAX], SAMPLE_RATE);
        assert_eq!(w.len(), 44 + 6);
        assert_eq!(&w[0..4], b"RIFF");
        assert_eq!(u32_at(&w, 4), 36 + 6);
        assert_eq!(&w[8..16], b"WAVEfmt ");
        assert_eq!(u32_at(&w, 16), 16);
        assert_eq!(u16_at(&w, 20), 1, "PCM");
        assert_eq!(u16_at(&w, 22), 1, "mono");
        assert_eq!(u32_at(&w, 24), 16_000);
        assert_eq!(u32_at(&w, 28), 32_000, "byte rate");
        assert_eq!((u16_at(&w, 32), u16_at(&w, 34)), (2, 16));
        assert_eq!(&w[36..40], b"data");
        assert_eq!(u32_at(&w, 40), 6);
        assert_eq!(
            &w[44..],
            &[1, 0, 0xFE, 0xFF, 0xFF, 0x7F],
            "little-endian samples"
        );
    }

    #[test]
    fn empty_wav_is_just_a_header() {
        let w = wav(&[], SAMPLE_RATE);
        assert_eq!((w.len(), u32_at(&w, 4), u32_at(&w, 40)), (44, 36, 0));
    }

    #[test]
    fn wav_peak_is_the_loudest_sample() {
        let wav = |v: &[i16]| {
            let mut b = vec![0u8; 44];
            for x in v {
                b.extend_from_slice(&x.to_le_bytes());
            }
            b
        };
        assert_eq!(wav_peak(&[]), 0.0);
        assert_eq!(wav_peak(&wav(&[0, 0, 0])), 0.0);
        assert!((wav_peak(&wav(&[0, -16384, 100])) - 0.5).abs() < 1e-4);
        assert!(
            wav_peak(&wav(&[3, -2])) < 0.0005,
            "a muted microphone's dither counts as silent"
        );
    }

    #[test]
    fn rms_levels() {
        assert_eq!(rms(&[]), 0.0);
        assert_eq!(rms(&[0; 100]), 0.0);
        assert!((rms(&[i16::MIN, i16::MIN]) - 1.0).abs() < 1e-6);
        let sine: Vec<i16> = (0..1600)
            .map(|i| ((i as f32 * 0.1).sin() * 16384.0) as i16)
            .collect();
        let r = rms(&sine);
        assert!((r - 0.5 / 2f32.sqrt()).abs() < 0.01, "{r}");
    }

    #[test]
    fn meter_emits_20_hz_across_packet_boundaries() {
        let (mut levels, mut sofar) = (Vec::new(), Vec::new());
        let mut m = Meter::new(|l, s: &[i16]| {
            levels.push(l);
            sofar.push(s.len());
        });
        m.feed(&[0; 799]);
        m.feed(&[i16::MIN; 1]); // completes the first 800
        m.feed(&[i16::MIN; 1700]); // two more, 100 left over
        drop(m);
        assert_eq!(levels.len(), 3);
        assert_eq!(
            sofar,
            [800, 1600, 2400],
            "each tick sees the audio up to its end"
        );
        assert!(levels[0] > 0.0 && levels[0] < 0.1);
        assert!((levels[1] - 1.0).abs() < 1e-6);
    }

    #[test]
    fn meter_caps_at_60_seconds() {
        let mut n = 0;
        let mut m = Meter::new(|_, _: &[i16]| n += 1);
        m.feed(&vec![0; MAX_SAMPLES - 10]);
        assert!(!m.full());
        m.feed(&[0; 50]);
        assert!(m.full());
        m.feed(&[0; 50]);
        assert_eq!(m.buf.len(), MAX_SAMPLES);
        drop(m);
        assert_eq!(n, 60 * 20);
    }

    #[test]
    fn errors_map_to_plain_words() {
        let e = |h: HRESULT| AudioError::from(windows::core::Error::from(h));
        assert_eq!(e(E_NOTFOUND), AudioError::NoMicrophone);
        assert_eq!(e(E_ACCESSDENIED), AudioError::Blocked);
        assert_eq!(e(AUDCLNT_E_DEVICE_INVALIDATED), AudioError::NoMicrophone);
        assert!(AudioError::Blocked.to_string().contains("Privacy"));
    }

    #[test]
    fn list_input_devices_does_not_fail() {
        let d = list_input_devices().unwrap();
        assert!(d.iter().filter(|d| d.is_default).count() <= 1);
    }

    #[test]
    fn unknown_device_is_no_microphone() {
        let r = Recorder::start(Some("not-a-device".into()), |_| {});
        assert!(matches!(r, Err(AudioError::NoMicrophone)), "{:?}", r.err());
    }

    /// Run by hand: `cargo test -p teko-win audio -- --ignored --nocapture`. Audio stays in memory.
    #[test]
    #[ignore = "records 1 s of what the real speakers play"]
    fn records_the_speakers() {
        let rec = Recorder::start_speakers(|_| {}).unwrap();
        thread::sleep(Duration::from_millis(1000));
        let w = rec.stop().unwrap();
        // A WAV header, and at most one second of 16 kHz mono (none while nothing plays).
        assert!(
            w.len() >= 44 && w.len() <= 44 + 2 * SAMPLE_RATE as usize + 3200,
            "{}",
            w.len()
        );
        println!("speakers: {} bytes, peak {}", w.len(), wav_peak(&w));
    }

    #[test]
    #[ignore = "records 1 s from the real default microphone"]
    fn records_one_second() {
        println!("devices: {:?}", list_input_devices());
        let levels = Arc::new(std::sync::Mutex::new(Vec::new()));
        let l2 = levels.clone();
        let rec = Recorder::start(None, move |l| l2.lock().unwrap().push(l)).unwrap();
        thread::sleep(Duration::from_millis(1000));
        let w = rec.stop().unwrap();
        let levels = levels.lock().unwrap();
        let samples = (w.len() - 44) / 2;
        println!(
            "samples {samples}, levels {}, max {:?}",
            levels.len(),
            levels.iter().cloned().fold(0f32, f32::max)
        );
        assert!((14_000..=18_000).contains(&samples), "{samples}");
        assert!(levels.len() >= 17);
    }
}
