//! Speaking faster or slower without changing the pitch (WSOLA: overlap-add of short windows,
//! each picked to line up with the sound before it). Works on audio as it arrives, so a streamed
//! voice can be sped up while it plays. 16-bit mono.

const WINDOW: usize = 720; // 30 ms at 24 kHz
const HOP: usize = WINDOW / 2; // output advances by half a window
const SEARCH: usize = 180; // how far a window may slide to find a better match
pub const MIN_SPEED: f64 = 0.5;
pub const MAX_SPEED: f64 = 2.0;

pub struct Stretch {
    speed: f64,
    input: Vec<f32>,
    /// Absolute index of `input[0]`.
    base: usize,
    /// Where the next window nominally starts, in absolute input samples.
    next_nominal: f64,
    /// Where the previous window was actually taken from (absolute), if there was one.
    prev_pos: Option<usize>,
    /// Overlap-add accumulator; its first sample is output position `emitted`.
    acc: Vec<f32>,
    emitted: usize,
    frames: usize,
    window: Vec<f32>,
}

impl Stretch {
    /// `speed` 1.0 is unchanged; 1.5 is one and a half times as fast. Clamped to 0.5 to 2.0.
    pub fn new(speed: f64) -> Self {
        let window = (0..WINDOW)
            .map(|i| 0.5 - 0.5 * (2.0 * std::f32::consts::PI * i as f32 / WINDOW as f32).cos())
            .collect();
        Stretch {
            speed: if speed.is_finite() {
                speed.clamp(MIN_SPEED, MAX_SPEED)
            } else {
                1.0
            },
            input: Vec::new(),
            base: 0,
            next_nominal: 0.0,
            prev_pos: None,
            acc: Vec::new(),
            emitted: 0,
            frames: 0,
            window,
        }
    }

    fn passthrough(&self) -> bool {
        (self.speed - 1.0).abs() < 0.01
    }

    /// Takes more input; returns the output that is complete.
    pub fn push(&mut self, pcm: &[i16]) -> Vec<i16> {
        if self.passthrough() {
            return pcm.to_vec();
        }
        self.input.extend(pcm.iter().map(|v| f32::from(*v)));
        self.run(false)
    }

    /// No more input: returns the rest.
    pub fn finish(&mut self) -> Vec<i16> {
        if self.passthrough() {
            return Vec::new();
        }
        self.run(true)
    }

    fn at(&self, abs: usize) -> f32 {
        abs.checked_sub(self.base)
            .and_then(|i| self.input.get(i))
            .copied()
            .unwrap_or(0.0)
    }

    fn run(&mut self, last: bool) -> Vec<i16> {
        let hop_in = HOP as f64 * self.speed;
        loop {
            let nominal = self.next_nominal.round() as usize;
            // A window needs its whole span, plus room to slide, to be in the input.
            let need = nominal + WINDOW + SEARCH;
            let have = self.base + self.input.len();
            if have < need && !(last && nominal < have) {
                break;
            }
            // Choose the position whose start best continues the previous window's tail.
            let pos = match self.prev_pos {
                None => nominal,
                Some(prev) => {
                    let target = prev + HOP;
                    let lo = nominal.saturating_sub(SEARCH).max(self.base);
                    let (mut best, mut best_score) = (nominal, f32::MIN);
                    let mut cand = lo;
                    while cand <= nominal + SEARCH {
                        let mut score = 0.0;
                        for i in (0..WINDOW / 2).step_by(2) {
                            score += self.at(cand + i) * self.at(target + i);
                        }
                        if score > best_score {
                            (best, best_score) = (cand, score);
                        }
                        cand += 2;
                    }
                    best
                }
            };
            // Add the window at the next output position.
            let out_start = self.frames * HOP;
            let rel = out_start - self.emitted;
            if self.acc.len() < rel + WINDOW {
                self.acc.resize(rel + WINDOW, 0.0);
            }
            for i in 0..WINDOW {
                self.acc[rel + i] += self.at(pos + i) * self.window[i];
            }
            self.frames += 1;
            self.prev_pos = Some(pos);
            self.next_nominal += hop_in;
            if last && nominal + WINDOW >= have {
                break;
            }
        }
        // Output before the next window starts can no longer change.
        let complete = if last {
            self.acc.len()
        } else {
            (self.frames * HOP)
                .saturating_sub(self.emitted)
                .min(self.acc.len())
        };
        let out: Vec<i16> = self
            .acc
            .drain(..complete)
            .map(|v| v.round().clamp(-32768.0, 32767.0) as i16)
            .collect();
        self.emitted += complete;
        // Input before the earliest sample any later window can look at is no longer needed.
        let keep_from = self
            .prev_pos
            .unwrap_or(0)
            .min(self.next_nominal as usize)
            .saturating_sub(SEARCH + HOP);
        if keep_from > self.base + 8192 {
            let drop = keep_from - self.base;
            self.input.drain(..drop);
            self.base += drop;
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sine(hz: f32, secs: f32, rate: f32) -> Vec<i16> {
        (0..(secs * rate) as usize)
            .map(|i| ((i as f32 * hz * 2.0 * std::f32::consts::PI / rate).sin() * 12_000.0) as i16)
            .collect()
    }

    fn all(speed: f64, pcm: &[i16], chunk: usize) -> Vec<i16> {
        let mut s = Stretch::new(speed);
        let mut out = Vec::new();
        for c in pcm.chunks(chunk) {
            out.extend(s.push(c));
        }
        out.extend(s.finish());
        out
    }

    /// Frequency by counting upward zero crossings.
    fn hz(pcm: &[i16], rate: f32) -> f32 {
        let crossings = pcm.windows(2).filter(|w| w[0] < 0 && w[1] >= 0).count();
        crossings as f32 * rate / pcm.len() as f32
    }

    #[test]
    fn normal_speed_is_untouched() {
        let x = sine(220.0, 0.5, 24_000.0);
        assert_eq!(all(1.0, &x, 777), x);
        assert_eq!(
            all(1.004, &x, 777),
            x,
            "within one percent counts as normal"
        );
    }

    #[test]
    fn faster_is_shorter_and_slower_is_longer() {
        let x = sine(220.0, 2.0, 24_000.0);
        for (speed, want) in [(1.5, 1.0 / 1.5), (2.0, 0.5), (0.75, 1.0 / 0.75), (0.5, 2.0)] {
            let y = all(speed, &x, 1920);
            let ratio = y.len() as f64 / x.len() as f64;
            assert!(
                (ratio - want).abs() < 0.06,
                "speed {speed}: length ratio {ratio} (wanted {want})"
            );
        }
    }

    #[test]
    fn pitch_does_not_change() {
        let x = sine(220.0, 2.0, 24_000.0);
        for speed in [1.5, 0.75, 2.0] {
            let y = all(speed, &x, 1920);
            let f = hz(&y[2000..y.len() - 2000], 24_000.0);
            assert!((f - 220.0).abs() < 6.0, "speed {speed}: {f} Hz");
        }
    }

    #[test]
    fn chunk_size_does_not_change_the_result() {
        let x = sine(180.0, 1.5, 24_000.0);
        let whole = all(1.3, &x, x.len());
        assert_eq!(all(1.3, &x, 1920), whole);
        assert_eq!(all(1.3, &x, 97), whole);
    }

    #[test]
    fn loudness_is_kept_and_nothing_clips() {
        let x = sine(300.0, 1.0, 24_000.0);
        let y = all(1.6, &x, 1920);
        let peak = |v: &[i16]| v.iter().map(|s| i32::from(s.unsigned_abs())).max().unwrap();
        assert!(peak(&y) <= peak(&x) + 1_500, "{} vs {}", peak(&y), peak(&x));
        assert!(peak(&y) > peak(&x) * 8 / 10);
    }

    #[test]
    fn tiny_and_empty_input_do_not_panic_and_keep_their_sound() {
        assert!(all(1.5, &[], 10).is_empty());
        let short = sine(200.0, 0.01, 24_000.0); // 240 samples, shorter than a window
        let y = all(1.5, &short, 50);
        assert!(!y.is_empty() && y.len() <= short.len() + WINDOW);
    }

    #[test]
    fn out_of_range_speeds_are_clamped() {
        let x = sine(220.0, 1.0, 24_000.0);
        assert!(all(10.0, &x, 1920).len() as f64 / x.len() as f64 > 0.4);
        assert!(all(0.01, &x, 1920).len() as f64 / (x.len() as f64) < 2.2);
        assert_eq!(all(f64::NAN, &x, 1920), x);
    }
}
