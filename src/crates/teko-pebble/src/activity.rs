//! What Pebble is doing, as one small state machine: a cue goes in, the next state and the pose to
//! show come out. The app sends cues (a hold began, an answer arrived, ...) instead of setting moods
//! and reactions one call at a time, so the same cue always looks the same.

use crate::Mood;
use teko_core::life::TekoEvent;

/// After this long with no cue, a resting Pebble falls asleep.
pub const SLEEP_AFTER_MS: u64 = 10 * 60 * 1000;
/// How long Happy or Oops stay before Pebble settles back to idle.
pub const SETTLE_MS: u64 = 4_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Activity {
    #[default]
    Idle,
    Listening,
    Thinking,
    Reading,
    Happy,
    Failed,
    Asleep,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cue {
    /// The shortcut is held and the microphone is open.
    HoldStart,
    /// Something was asked (typed, spoken or an action) and an answer is coming.
    Ask,
    Answer,
    Fail,
    ReadStart,
    ReadEnd,
    /// Time passes: `idle_ms` since the last cue.
    Tick(u64),
    /// Someone used Teko (the shortcut, the tray): wake up.
    Wake,
}

/// What to show. `None` fields mean "leave as is".
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Pose {
    pub mood: Option<Mood>,
    pub react: Option<TekoEvent>,
}

const KEEP: Pose = Pose {
    mood: None,
    react: None,
};

fn show(mood: Mood, react: Option<TekoEvent>) -> Pose {
    Pose {
        mood: Some(mood),
        react,
    }
}

/// The next state and pose for `cue` in `state`. Sleeping Pebble wakes on anything but time.
pub fn step(state: Activity, cue: Cue) -> (Activity, Pose) {
    use Activity::*;
    if state == Asleep && !matches!(cue, Cue::Tick(_)) {
        // Wake first, then do what the cue asks.
        let (next, pose) = step(Idle, cue);
        return (
            next,
            Pose {
                mood: pose.mood.or(Some(Mood::Idle)),
                react: pose.react,
            },
        );
    }
    match (state, cue) {
        (Asleep, Cue::Tick(_)) => (Asleep, KEEP),
        (_, Cue::Wake) => (Idle, show(Mood::Idle, None)),
        (Idle | Happy | Failed | Reading | Thinking, Cue::HoldStart) => {
            (Listening, show(Mood::Listening, Some(TekoEvent::Listening)))
        }
        (Listening, Cue::HoldStart) => (Listening, KEEP),
        (Idle | Happy | Failed | Listening | Reading, Cue::Ask) => {
            (Thinking, show(Mood::Thinking, Some(TekoEvent::Thinking)))
        }
        (Thinking, Cue::Ask) => (Thinking, KEEP),
        (Idle | Listening | Thinking | Happy | Failed | Reading, Cue::Answer) => {
            (Happy, show(Mood::Happy, Some(TekoEvent::Answer)))
        }
        (Idle | Listening | Thinking | Happy | Failed | Reading, Cue::Fail) => {
            (Failed, show(Mood::Oops, Some(TekoEvent::Error)))
        }
        (Idle | Listening | Thinking | Happy | Failed, Cue::ReadStart) => (
            Reading,
            Pose {
                mood: None,
                react: Some(TekoEvent::Reading),
            },
        ),
        (Reading, Cue::ReadStart) => (Reading, KEEP),
        (Reading, Cue::ReadEnd) => (Idle, show(Mood::Idle, None)),
        (s, Cue::ReadEnd) => (s, KEEP),
        (Happy | Failed, Cue::Tick(ms)) if ms >= SETTLE_MS => (Idle, show(Mood::Idle, None)),
        (Idle, Cue::Tick(ms)) if ms >= SLEEP_AFTER_MS => (Asleep, show(Mood::Sleeping, None)),
        (s, Cue::Tick(_)) => (s, KEEP),
        (Asleep, _) => unreachable!("handled above"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Activity::*;

    const STATES: [Activity; 7] = [Idle, Listening, Thinking, Reading, Happy, Failed, Asleep];

    #[test]
    fn holding_listens_then_asking_thinks_then_the_answer_is_happy() {
        let (s, p) = step(Idle, Cue::HoldStart);
        assert_eq!(
            (s, p.mood, p.react),
            (Listening, Some(Mood::Listening), Some(TekoEvent::Listening))
        );
        let (s, p) = step(s, Cue::Ask);
        assert_eq!(
            (s, p.mood, p.react),
            (Thinking, Some(Mood::Thinking), Some(TekoEvent::Thinking))
        );
        let (s, p) = step(s, Cue::Answer);
        assert_eq!(
            (s, p.mood, p.react),
            (Happy, Some(Mood::Happy), Some(TekoEvent::Answer))
        );
    }

    #[test]
    fn errors_show_oops_from_every_awake_state() {
        for s in [Idle, Listening, Thinking, Happy, Failed, Reading] {
            let (n, p) = step(s, Cue::Fail);
            assert_eq!(
                (n, p.mood, p.react),
                (Failed, Some(Mood::Oops), Some(TekoEvent::Error)),
                "{s:?}"
            );
        }
    }

    #[test]
    fn reading_starts_from_anywhere_awake_and_ends_at_idle() {
        for s in [Idle, Listening, Thinking, Happy, Failed] {
            let (n, p) = step(s, Cue::ReadStart);
            assert_eq!((n, p.react), (Reading, Some(TekoEvent::Reading)), "{s:?}");
        }
        assert_eq!(
            step(Reading, Cue::ReadStart),
            (Reading, KEEP),
            "no second reaction"
        );
        assert_eq!(step(Reading, Cue::ReadEnd), (Idle, show(Mood::Idle, None)));
        assert_eq!(
            step(Thinking, Cue::ReadEnd),
            (Thinking, KEEP),
            "a read that ends does not cut the thinking"
        );
    }

    #[test]
    fn happy_and_oops_settle_after_a_few_seconds_only() {
        for s in [Happy, Failed] {
            assert_eq!(step(s, Cue::Tick(SETTLE_MS - 1)), (s, KEEP));
            assert_eq!(
                step(s, Cue::Tick(SETTLE_MS)),
                (Idle, show(Mood::Idle, None))
            );
        }
        assert_eq!(
            step(Thinking, Cue::Tick(u64::MAX)),
            (Thinking, KEEP),
            "busy Pebble never sleeps"
        );
        assert_eq!(step(Listening, Cue::Tick(u64::MAX)), (Listening, KEEP));
        assert_eq!(step(Reading, Cue::Tick(u64::MAX)), (Reading, KEEP));
    }

    #[test]
    fn idle_pebble_falls_asleep_after_ten_minutes_and_wakes_on_any_cue() {
        assert_eq!(step(Idle, Cue::Tick(SLEEP_AFTER_MS - 1)), (Idle, KEEP));
        assert_eq!(
            step(Idle, Cue::Tick(SLEEP_AFTER_MS)),
            (Asleep, show(Mood::Sleeping, None))
        );
        assert_eq!(
            step(Asleep, Cue::Tick(u64::MAX)),
            (Asleep, KEEP),
            "time alone never wakes it"
        );
        for cue in [
            Cue::Wake,
            Cue::HoldStart,
            Cue::Ask,
            Cue::Answer,
            Cue::Fail,
            Cue::ReadStart,
            Cue::ReadEnd,
        ] {
            let (n, p) = step(Asleep, cue);
            assert_ne!(n, Asleep, "{cue:?}");
            assert!(p.mood.is_some(), "{cue:?} wakes with a mood");
        }
        assert_eq!(
            step(Asleep, Cue::HoldStart).1.mood,
            Some(Mood::Listening),
            "the cue's own pose wins"
        );
        assert_eq!(step(Asleep, Cue::Wake), (Idle, show(Mood::Idle, None)));
    }

    #[test]
    fn every_state_and_cue_is_defined_and_idempotent_cues_keep_the_state() {
        let cues = [
            Cue::HoldStart,
            Cue::Ask,
            Cue::Answer,
            Cue::Fail,
            Cue::ReadStart,
            Cue::ReadEnd,
            Cue::Tick(0),
            Cue::Tick(SLEEP_AFTER_MS),
            Cue::Wake,
        ];
        for s in STATES {
            for c in cues {
                let (n, _) = step(s, c); // never panics
                if s != Asleep && !matches!(c, Cue::Tick(_)) {
                    assert_ne!(n, Asleep, "only time puts Pebble to sleep: {s:?} {c:?}");
                }
            }
        }
        assert_eq!(step(Listening, Cue::HoldStart), (Listening, KEEP));
        assert_eq!(step(Thinking, Cue::Ask), (Thinking, KEEP));
    }

    #[test]
    fn every_mood_the_machine_shows_exists_in_the_six() {
        for s in STATES {
            for c in [
                Cue::HoldStart,
                Cue::Ask,
                Cue::Answer,
                Cue::Fail,
                Cue::Wake,
                Cue::Tick(SLEEP_AFTER_MS),
            ] {
                if let Some(m) = step(s, c).1.mood {
                    assert!(Mood::ALL.contains(&m));
                }
            }
        }
        assert_eq!(Mood::ALL.len(), 6);
    }
}
