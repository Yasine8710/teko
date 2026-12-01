//! Knowing when the person has finished speaking, from the microphone level alone.
//!
//! It learns the room's noise in the first moments, calls it speech when the level clearly
//! rises above that, and calls it the end when the level has stayed low for a while after
//! speech. If nobody says anything for a while it gives up. Pure: fed one level at a time.

/// Levels arrive about every 50 ms.
pub const TICK_MS: u32 = 50;
/// The card's live transcript asks again once this much new speech has come in. Each answer
/// takes about a second, so several overlap; that keeps new words coming every few tenths.
pub const LIVE_EVERY_MS: u32 = 350;
/// Live transcript requests waiting at once, at most.
pub const LIVE_MAX: usize = 3;
/// Quiet this long after speech means the sentence is over.
const END_QUIET_MS: u32 = 800;
/// Speech must last this long to count (a cough or a click is not a command).
const MIN_SPEECH_MS: u32 = 250;
/// No speech at all by now: give up.
const GIVE_UP_MS: u32 = 7000;
/// Never listen longer than this.
const MAX_MS: u32 = 15_000;
const LEARN_MS: u32 = 250;
const FLOOR_MIN: f32 = 0.004;
/// Above this a level is a voice, not the room.
const NOISE_MAX: f32 = 0.08;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    /// Nothing to report yet.
    Listening,
    /// The person started talking (for the picture, not for acting).
    Speaking,
    /// They finished: stop recording and go.
    Done,
    /// Nobody spoke, or only a click: stop and say so.
    NoSpeech,
}

pub struct Endpoint {
    elapsed: u32,
    floor: f32,
    learned: u32,
    floor_set: bool,
    speech_ms: u32,
    quiet_ms: u32,
    spoke: bool,
    finished: bool,
    end_quiet_ms: u32,
    max_ms: u32,
    give_up_ms: u32,
}

impl Default for Endpoint {
    fn default() -> Self {
        Endpoint {
            elapsed: 0,
            floor: FLOOR_MIN,
            learned: 0,
            floor_set: false,
            speech_ms: 0,
            quiet_ms: 0,
            spoke: false,
            finished: false,
            end_quiet_ms: END_QUIET_MS,
            max_ms: MAX_MS,
            give_up_ms: GIVE_UP_MS,
        }
    }
}

impl Endpoint {
    pub fn new() -> Self {
        Self::default()
    }

    /// For dictation: people pause to think, so the end needs 3 s of quiet, and one take may
    /// run 10 minutes.
    pub fn dictation() -> Self {
        Endpoint {
            end_quiet_ms: 3000,
            max_ms: 600_000,
            give_up_ms: 10_000,
            ..Self::default()
        }
    }

    /// The level (0 to 1) that counts as speech right now.
    pub fn threshold(&self) -> f32 {
        (self.floor * 3.0).max(0.01)
    }

    pub fn push(&mut self, level: f32) -> Event {
        if self.finished {
            return Event::Listening;
        }
        self.elapsed += TICK_MS;
        let level = level.clamp(0.0, 1.0);
        if self.learned < LEARN_MS && !self.spoke {
            self.learned += TICK_MS;
            // Only quiet levels describe the room. A person who starts talking at once must not
            // be mistaken for noise.
            if level < NOISE_MAX {
                self.floor = if self.floor_set {
                    self.floor.min(level.max(FLOOR_MIN))
                } else {
                    level.max(FLOOR_MIN)
                };
                self.floor_set = true;
            }
        }
        let loud = level > self.threshold();
        if loud {
            self.speech_ms += TICK_MS;
            self.quiet_ms = 0;
            if self.speech_ms >= MIN_SPEECH_MS && !self.spoke {
                self.spoke = true;
                return Event::Speaking;
            }
        } else if self.spoke {
            self.quiet_ms += TICK_MS;
            if self.quiet_ms >= self.end_quiet_ms {
                self.finished = true;
                return Event::Done;
            }
        } else {
            // a short noise before real speech does not count towards it
            self.speech_ms = self.speech_ms.saturating_sub(TICK_MS);
        }
        if self.elapsed >= self.max_ms {
            self.finished = true;
            return if self.spoke {
                Event::Done
            } else {
                Event::NoSpeech
            };
        }
        if !self.spoke && self.elapsed >= self.give_up_ms {
            self.finished = true;
            return Event::NoSpeech;
        }
        Event::Listening
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn feed(e: &mut Endpoint, level: f32, ms: u32) -> Vec<Event> {
        (0..ms / TICK_MS).map(|_| e.push(level)).collect()
    }

    fn has(v: &[Event], ev: Event) -> bool {
        v.contains(&ev)
    }

    #[test]
    fn dictation_waits_through_a_thinking_pause() {
        let mut e = Endpoint::dictation();
        feed(&mut e, 0.0, 300);
        assert!(has(&feed(&mut e, 0.3, 600), Event::Speaking));
        assert!(
            !has(&feed(&mut e, 0.0, 2500), Event::Done),
            "a 2.5 s pause is thinking"
        );
        feed(&mut e, 0.3, 500);
        assert!(has(&feed(&mut e, 0.0, 3100), Event::Done));
    }

    #[test]
    fn a_sentence_followed_by_a_pause_ends_after_under_a_second() {
        let mut e = Endpoint::new();
        assert!(!has(&feed(&mut e, 0.006, 400), Event::Done));
        let talk = feed(&mut e, 0.15, 1800);
        assert!(has(&talk, Event::Speaking));
        let quiet = feed(&mut e, 0.006, 1500);
        let at = quiet.iter().position(|x| *x == Event::Done).expect("ended");
        let ms = (at as u32 + 1) * TICK_MS;
        assert!((750..=850).contains(&ms), "ended after {ms} ms of quiet");
        assert!(
            feed(&mut e, 0.2, 500)
                .iter()
                .all(|x| *x == Event::Listening),
            "nothing more after the end"
        );
    }

    #[test]
    fn small_pauses_between_words_do_not_end_it() {
        let mut e = Endpoint::new();
        feed(&mut e, 0.006, 300);
        for _ in 0..5 {
            assert!(!has(&feed(&mut e, 0.15, 600), Event::Done));
            assert!(
                !has(&feed(&mut e, 0.006, 600), Event::Done),
                "a breath is not the end"
            );
        }
    }

    #[test]
    fn silence_gives_up_after_seven_seconds_with_no_speech() {
        let mut e = Endpoint::new();
        let v = feed(&mut e, 0.005, 8000);
        let at = v
            .iter()
            .position(|x| *x == Event::NoSpeech)
            .expect("gave up");
        assert!(((at as u32 + 1) * TICK_MS).abs_diff(7000) <= TICK_MS);
        assert!(!has(&v, Event::Done) && !has(&v, Event::Speaking));
    }

    #[test]
    fn a_click_or_cough_is_not_speech() {
        let mut e = Endpoint::new();
        feed(&mut e, 0.006, 300);
        assert!(
            !has(&feed(&mut e, 0.4, 100), Event::Speaking),
            "100 ms is a click"
        );
        feed(&mut e, 0.006, 3000);
        let v = feed(&mut e, 0.005, 4000);
        assert!(has(&v, Event::NoSpeech) && !has(&v, Event::Done));
    }

    #[test]
    fn a_noisy_room_raises_the_bar_and_quiet_speech_still_counts_in_a_quiet_one() {
        let mut noisy = Endpoint::new();
        feed(&mut noisy, 0.03, 300);
        assert!(noisy.threshold() >= 0.09 - 0.001, "{}", noisy.threshold());
        assert!(
            !has(&feed(&mut noisy, 0.05, 2000), Event::Speaking),
            "the room's own noise is not speech"
        );
        let mut quiet = Endpoint::new();
        feed(&mut quiet, 0.004, 300);
        assert!(
            has(&feed(&mut quiet, 0.05, 600), Event::Speaking),
            "a soft voice in a quiet room is"
        );
    }

    #[test]
    fn it_never_listens_longer_than_fifteen_seconds() {
        let mut e = Endpoint::new();
        feed(&mut e, 0.006, 300);
        let v = feed(&mut e, 0.15, 16_000);
        assert!(has(&v, Event::Done));
        let mut e2 = Endpoint::new();
        let v2 = feed(&mut e2, 0.15, 16_000);
        assert!(has(&v2, Event::Done) || has(&v2, Event::Speaking));
    }
}
