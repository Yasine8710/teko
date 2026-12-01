//! Live playback of 16-bit mono PCM that is still arriving (a streamed provider voice).
//!
//! The media player cannot play a file that is still downloading, so this feeds Windows' own
//! wave-out device with small buffers as they come. Everything happens on one worker thread that
//! owns the device; callers only send bytes and say "that was all" or "stop".
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::sync::Arc;
use std::time::Duration;

use windows::Win32::Media::Audio::{
    waveOutClose, waveOutGetPosition, waveOutOpen, waveOutPrepareHeader, waveOutReset,
    waveOutUnprepareHeader, waveOutWrite, CALLBACK_NULL, HWAVEOUT, WAVEFORMATEX, WAVEHDR,
    WAVE_FORMAT_PCM, WAVE_MAPPER,
};
use windows::Win32::Media::{MMTIME, TIME_SAMPLES};

/// Audio is held back until this much has arrived, so a slow first chunk cannot stutter.
const PREBUFFER_MS: usize = 120;
/// Buffers handed to the device are at least this long.
const BUFFER_MS: usize = 100;

enum Msg {
    Data(Vec<u8>),
    End,
    Stop,
}

/// A running stream of speech. Cheap to clone; every clone talks to the same device.
#[derive(Clone)]
pub struct PcmPlayer {
    tx: Sender<Msg>,
    done: Arc<AtomicBool>,
    /// Samples the device has played so far (for read-along).
    played: Arc<AtomicU64>,
}

struct InFlight {
    // Boxed so the addresses the device holds never move.
    _data: Box<[u8]>,
    header: Box<WAVEHDR>,
}

impl PcmPlayer {
    /// Opens the default output device for `rate` Hz mono 16-bit audio.
    pub fn start(rate: u32) -> Result<PcmPlayer, String> {
        let (tx, rx) = channel::<Msg>();
        let (ready_tx, ready_rx) = channel::<Result<(), String>>();
        let done = Arc::new(AtomicBool::new(false));
        let done2 = done.clone();
        let played = Arc::new(AtomicU64::new(0));
        let played2 = played.clone();
        std::thread::spawn(move || {
            let fmt = WAVEFORMATEX {
                wFormatTag: WAVE_FORMAT_PCM as u16,
                nChannels: 1,
                nSamplesPerSec: rate,
                nAvgBytesPerSec: rate * 2,
                nBlockAlign: 2,
                wBitsPerSample: 16,
                cbSize: 0,
            };
            let mut hwo = HWAVEOUT::default();
            let opened = unsafe {
                waveOutOpen(Some(&mut hwo), WAVE_MAPPER, &fmt, None, None, CALLBACK_NULL)
            };
            if opened != 0 {
                let _ = ready_tx.send(Err(format!(
                    "the sound device did not open (code {opened})"
                )));
                done2.store(true, Ordering::Release);
                return;
            }
            let _ = ready_tx.send(Ok(()));
            let bytes_per_ms = (rate as usize * 2) / 1000;
            let (pre, chunk) = (PREBUFFER_MS * bytes_per_ms, BUFFER_MS * bytes_per_ms);
            let mut inflight: VecDeque<InFlight> = VecDeque::new();
            let mut pending: Vec<u8> = Vec::new();
            let (mut started, mut ending) = (false, false);
            let size = std::mem::size_of::<WAVEHDR>() as u32;
            let queue = |bytes: Vec<u8>, inflight: &mut VecDeque<InFlight>| {
                let data = bytes.into_boxed_slice();
                let mut header = Box::new(WAVEHDR {
                    lpData: windows::core::PSTR(data.as_ptr() as *mut u8),
                    dwBufferLength: data.len() as u32,
                    ..Default::default()
                });
                unsafe {
                    if waveOutPrepareHeader(hwo, &mut *header, size) == 0 {
                        waveOutWrite(hwo, &mut *header, size);
                    }
                }
                inflight.push_back(InFlight {
                    _data: data,
                    header,
                });
            };
            loop {
                match rx.recv_timeout(Duration::from_millis(10)) {
                    Ok(Msg::Data(bytes)) => {
                        pending.extend_from_slice(&bytes);
                        if pending.len() >= if started { chunk } else { pre } {
                            started = true;
                            queue(std::mem::take(&mut pending), &mut inflight);
                        }
                    }
                    Ok(Msg::End) => {
                        ending = true;
                        if !pending.is_empty() {
                            queue(std::mem::take(&mut pending), &mut inflight);
                        }
                    }
                    Ok(Msg::Stop) | Err(RecvTimeoutError::Disconnected) => break,
                    Err(RecvTimeoutError::Timeout) => {}
                }
                // Free the buffers the device has finished with.
                while inflight.front().is_some_and(|b| b.header.dwFlags & 1 != 0) {
                    if let Some(mut b) = inflight.pop_front() {
                        unsafe { waveOutUnprepareHeader(hwo, &mut *b.header, size) };
                    }
                }
                if started {
                    let mut t = MMTIME {
                        wType: TIME_SAMPLES,
                        ..Default::default()
                    };
                    let size = std::mem::size_of::<MMTIME>() as u32;
                    if unsafe { waveOutGetPosition(hwo, &mut t, size) } == 0
                        && t.wType == TIME_SAMPLES
                    {
                        played2.store(u64::from(unsafe { t.u.sample }), Ordering::Release);
                    }
                }
                if ending && inflight.is_empty() {
                    break;
                }
            }
            unsafe {
                waveOutReset(hwo); // returns every buffer still queued
                for mut b in inflight.drain(..) {
                    waveOutUnprepareHeader(hwo, &mut *b.header, size);
                }
                waveOutClose(hwo);
            }
            done2.store(true, Ordering::Release);
        });
        ready_rx
            .recv()
            .map_err(|_| "the sound thread stopped".to_string())??;
        Ok(PcmPlayer { tx, done, played })
    }

    /// Queues more samples (little-endian 16-bit mono).
    pub fn write(&self, pcm: &[u8]) {
        let _ = self.tx.send(Msg::Data(pcm.to_vec()));
    }

    /// No more audio is coming: play what is queued, then close.
    pub fn end(&self) {
        let _ = self.tx.send(Msg::End);
    }

    /// Silence at once, dropping whatever was queued.
    pub fn stop(&self) {
        let _ = self.tx.send(Msg::Stop);
    }

    /// Samples played so far, updated about every 10 ms.
    pub fn played(&self) -> u64 {
        self.played.load(Ordering::Acquire)
    }

    /// True once everything has played (or it was stopped) and the device is closed.
    pub fn finished(&self) -> bool {
        self.done.load(Ordering::Acquire)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    fn silence(ms: usize, rate: usize) -> Vec<u8> {
        vec![0; rate * 2 * ms / 1000]
    }

    fn wait(p: &PcmPlayer, limit: Duration) -> bool {
        let t0 = Instant::now();
        while !p.finished() && t0.elapsed() < limit {
            std::thread::sleep(Duration::from_millis(10));
        }
        p.finished()
    }

    #[test]
    fn played_follows_the_device_while_it_plays() {
        let p = PcmPlayer::start(24_000).expect("an output device");
        p.write(&silence(600, 24_000));
        p.end();
        std::thread::sleep(Duration::from_millis(350));
        let n = p.played();
        // About 230 ms after the 120 ms prebuffer: well inside 50..600 ms of audio.
        assert!((1_200..14_400).contains(&n), "{n}");
        assert!(wait(&p, Duration::from_secs(3)));
    }

    #[test]
    fn queued_audio_plays_to_the_end_and_closes() {
        let p = PcmPlayer::start(24_000).expect("an output device");
        let t0 = Instant::now();
        for _ in 0..4 {
            p.write(&silence(50, 24_000)); // 200 ms in all, silent
        }
        p.end();
        assert!(wait(&p, Duration::from_secs(3)), "never finished");
        assert!(
            t0.elapsed() >= Duration::from_millis(150),
            "ended before the audio played: {:?}",
            t0.elapsed()
        );
    }

    #[test]
    fn stop_is_immediate_even_with_long_audio_queued() {
        let p = PcmPlayer::start(24_000).expect("an output device");
        p.write(&silence(10_000, 24_000)); // ten seconds of silence
        std::thread::sleep(Duration::from_millis(200));
        let t0 = Instant::now();
        p.stop();
        assert!(wait(&p, Duration::from_secs(2)));
        assert!(
            t0.elapsed() < Duration::from_millis(500),
            "{:?}",
            t0.elapsed()
        );
    }

    #[test]
    fn a_stream_shorter_than_the_prebuffer_still_plays_when_it_ends() {
        let p = PcmPlayer::start(24_000).expect("an output device");
        p.write(&silence(40, 24_000));
        p.end();
        assert!(wait(&p, Duration::from_secs(2)));
    }
}
