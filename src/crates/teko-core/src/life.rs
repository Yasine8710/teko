//! Pebble's life: what it does when nobody asks it for anything. Pure logic, no window: it is
//! told the time and where the pointer is, and answers with a pose, a face and a few small
//! effects. The window draws that and keeps the CPU cost low (see the pebble crate).
//!
//! Everything is a switch ([`Behavior`]); a personality is a named set of switches plus an
//! energy. Sizes are in design pixels (Pebble is 96 px wide); the window scales them.

use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Behavior {
    Float,
    Blink,
    Wander,
    Tilt,
    Notice,
    Follow,
    Poke,
    Hop,
    Wiggle,
    Spin,
    Stretch,
    Giggle,
    Think,
    Sleepy,
    Silly,
    Butterfly,
    Bubble,
    Stars,
    Hum,
    Teko,
    Clock,
}

impl Behavior {
    pub const ALL: [Behavior; 21] = [
        Behavior::Float,
        Behavior::Blink,
        Behavior::Wander,
        Behavior::Tilt,
        Behavior::Notice,
        Behavior::Follow,
        Behavior::Poke,
        Behavior::Hop,
        Behavior::Wiggle,
        Behavior::Spin,
        Behavior::Stretch,
        Behavior::Giggle,
        Behavior::Think,
        Behavior::Sleepy,
        Behavior::Silly,
        Behavior::Butterfly,
        Behavior::Bubble,
        Behavior::Stars,
        Behavior::Hum,
        Behavior::Teko,
        Behavior::Clock,
    ];
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Personality {
    Calm,
    Lively,
    #[default]
    Playful,
    Curious,
    Sleepy,
    Showtime,
    /// The person chose their own switches.
    Custom,
}

impl Personality {
    /// The switches this personality turns on, and its energy (0 to 10).
    pub fn preset(self) -> (Vec<Behavior>, u8) {
        use Behavior::*;
        match self {
            Personality::Calm => (vec![Blink], 0),
            Personality::Lively => (
                vec![Float, Blink, Wander, Tilt, Notice, Poke, Think, Teko, Clock],
                5,
            ),
            Personality::Playful | Personality::Custom => (
                vec![
                    Float, Blink, Wander, Tilt, Notice, Poke, Hop, Wiggle, Spin, Stretch, Giggle,
                    Hum, Teko, Clock,
                ],
                6,
            ),
            Personality::Curious => (
                vec![
                    Float, Blink, Wander, Tilt, Notice, Follow, Poke, Stretch, Giggle, Think,
                    Butterfly, Stars, Teko, Clock,
                ],
                6,
            ),
            Personality::Sleepy => (
                vec![Float, Blink, Tilt, Notice, Sleepy, Stars, Teko, Clock],
                4,
            ),
            Personality::Showtime => (Behavior::ALL.to_vec(), 9),
        }
    }
}

/// What the person chose in Settings.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct LifeConfig {
    pub personality: Personality,
    /// Used when the personality is `Custom`.
    pub custom: BTreeSet<Behavior>,
    pub energy: u8,
}

impl Default for LifeConfig {
    fn default() -> Self {
        let (on, energy) = Personality::Playful.preset();
        LifeConfig {
            personality: Personality::Playful,
            custom: on.into_iter().collect(),
            energy,
        }
    }
}

impl LifeConfig {
    pub fn behaviors(&self) -> BTreeSet<Behavior> {
        match self.personality {
            Personality::Custom => self.custom.clone(),
            p => p.preset().0.into_iter().collect(),
        }
    }

    pub fn energy(&self) -> u8 {
        match self.personality {
            Personality::Custom => self.energy.min(10),
            p => p.preset().1,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Face {
    Open,
    Big,
    Half,
    Shut,
    Happy,
    Sad,
    Wink,
    Heart,
    Star,
    Dizzy,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FxKind {
    Heart,
    Note,
    Spark,
    Zz,
    Bang,
    Dots,
    Sweat,
    Droplets,
    Sun,
    Waves,
    Bubble,
    Butterfly,
    Flash,
    Orbit,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Gesture {
    Hop,
    DoubleHop,
    Bounce,
    Wiggle,
    Shiver,
    Shake,
    Spin,
    Roll,
    Stretch,
    Nod,
    Peekaboo,
    Giggle,
    Wink,
    Hearts,
    Sparkle,
    Curious,
    Think,
    Surprise,
    Yawn,
    Sigh,
    Doze,
    Sneeze,
    Hiccup,
    Dizzy,
    Hum,
    Stargaze,
    Bubble,
    Butterfly,
    Wave,
    Morning,
    // what Teko does
    Answer,
    Error,
    Thinking,
    Listening,
    Reading,
    Copied,
    Captured,
}

impl Gesture {
    pub const ALL: [Gesture; 37] = [
        Gesture::Hop,
        Gesture::DoubleHop,
        Gesture::Bounce,
        Gesture::Wiggle,
        Gesture::Shiver,
        Gesture::Shake,
        Gesture::Spin,
        Gesture::Roll,
        Gesture::Stretch,
        Gesture::Nod,
        Gesture::Peekaboo,
        Gesture::Giggle,
        Gesture::Wink,
        Gesture::Hearts,
        Gesture::Sparkle,
        Gesture::Curious,
        Gesture::Think,
        Gesture::Surprise,
        Gesture::Yawn,
        Gesture::Sigh,
        Gesture::Doze,
        Gesture::Sneeze,
        Gesture::Hiccup,
        Gesture::Dizzy,
        Gesture::Hum,
        Gesture::Stargaze,
        Gesture::Bubble,
        Gesture::Butterfly,
        Gesture::Wave,
        Gesture::Morning,
        Gesture::Answer,
        Gesture::Error,
        Gesture::Thinking,
        Gesture::Listening,
        Gesture::Reading,
        Gesture::Copied,
        Gesture::Captured,
    ];

    /// The name pages use for it.
    pub fn name(self) -> &'static str {
        match self {
            Gesture::Hop => "hop",
            Gesture::DoubleHop => "double_hop",
            Gesture::Bounce => "bounce",
            Gesture::Wiggle => "wiggle",
            Gesture::Shiver => "shiver",
            Gesture::Shake => "shake",
            Gesture::Spin => "spin",
            Gesture::Roll => "roll",
            Gesture::Stretch => "stretch",
            Gesture::Nod => "nod",
            Gesture::Peekaboo => "peekaboo",
            Gesture::Giggle => "giggle",
            Gesture::Wink => "wink",
            Gesture::Hearts => "hearts",
            Gesture::Sparkle => "sparkle",
            Gesture::Curious => "curious",
            Gesture::Think => "think",
            Gesture::Surprise => "surprise",
            Gesture::Yawn => "yawn",
            Gesture::Sigh => "sigh",
            Gesture::Doze => "doze",
            Gesture::Sneeze => "sneeze",
            Gesture::Hiccup => "hiccup",
            Gesture::Dizzy => "dizzy",
            Gesture::Hum => "hum",
            Gesture::Stargaze => "stargaze",
            Gesture::Bubble => "bubble",
            Gesture::Butterfly => "butterfly",
            Gesture::Wave => "wave",
            Gesture::Morning => "morning",
            Gesture::Answer => "answer",
            Gesture::Error => "error",
            Gesture::Thinking => "thinking",
            Gesture::Listening => "listening",
            Gesture::Reading => "reading",
            Gesture::Copied => "copied",
            Gesture::Captured => "captured",
        }
    }

    pub fn parse(name: &str) -> Option<Gesture> {
        Gesture::ALL.into_iter().find(|g| g.name() == name)
    }

    pub fn duration_ms(self) -> u64 {
        use Gesture::*;
        match self {
            Hop => 650,
            DoubleHop => 1100,
            Bounce => 1200,
            Wiggle | Shiver | Shake | Nod | Copied => 900,
            Spin => 800,
            Roll => 1100,
            Stretch => 1300,
            Peekaboo => 2600,
            Giggle => 1000,
            Wink => 700,
            Hearts | Sparkle | Answer => 1800,
            Curious => 1400,
            Think => 1800,
            Surprise => 900,
            Yawn => 1600,
            Sigh => 1500,
            Doze => 4600,
            Sneeze => 1200,
            Hiccup => 1400,
            Dizzy => 1900,
            Hum => 2600,
            Stargaze => 3200,
            Bubble => 2800,
            Butterfly => 4200,
            Wave => 1500,
            Morning => 2400,
            Error => 1600,
            Thinking => 2600,
            Listening => 2600,
            Reading => 3200,
            Captured => 800,
        }
    }

    /// The face it makes; `None` keeps the normal one (and blinking).
    pub fn face(self) -> Face {
        use Gesture::*;
        match self {
            Hop | DoubleHop | Wiggle | Spin | Roll | Nod | Giggle | Hum | Wave | Copied => {
                Face::Happy
            }
            Shiver | Error => Face::Sad,
            Shake | Stretch | Yawn | Doze | Sneeze | Morning => Face::Shut,
            Wink | Captured => Face::Wink,
            Hearts | Answer => Face::Heart,
            Sparkle | Stargaze => Face::Star,
            Surprise | Hiccup | Listening => Face::Big,
            Sigh => Face::Half,
            Dizzy => Face::Dizzy,
            _ => Face::Open,
        }
    }

    /// Where the eyes look while it plays, if it says.
    pub fn eyes(self) -> Option<(i8, i8)> {
        use Gesture::*;
        match self {
            Peekaboo => Some((-3, 0)),
            Curious => Some((2, -1)),
            Think => Some((3, -2)),
            Stargaze => Some((0, -2)),
            Bubble => Some((1, -2)),
            _ => None,
        }
    }

    /// The switch that lets it happen by itself.
    pub fn behavior(self) -> Behavior {
        use Gesture::*;
        match self {
            Hop | DoubleHop | Bounce => Behavior::Hop,
            Wiggle | Shiver | Shake => Behavior::Wiggle,
            Spin | Roll => Behavior::Spin,
            Stretch | Nod | Peekaboo => Behavior::Stretch,
            Giggle | Wink | Hearts | Sparkle | Wave => Behavior::Giggle,
            Curious | Think | Surprise => Behavior::Think,
            Yawn | Sigh | Doze => Behavior::Sleepy,
            Sneeze | Hiccup | Dizzy => Behavior::Silly,
            Hum => Behavior::Hum,
            Stargaze => Behavior::Stars,
            Bubble => Behavior::Bubble,
            Butterfly => Behavior::Butterfly,
            Morning => Behavior::Clock,
            Answer | Error | Thinking | Listening | Reading | Copied | Captured => Behavior::Teko,
        }
    }

    pub fn fx(self) -> &'static [FxKind] {
        use Gesture::*;
        match self {
            Shiver | Error => &[FxKind::Sweat],
            Sneeze => &[FxKind::Droplets],
            Hearts => &[FxKind::Heart, FxKind::Heart, FxKind::Heart],
            Answer => &[FxKind::Heart, FxKind::Heart],
            Sparkle => &[FxKind::Spark, FxKind::Spark, FxKind::Spark],
            Stargaze => &[FxKind::Spark, FxKind::Spark, FxKind::Spark, FxKind::Spark],
            Think | Thinking | Sigh => &[FxKind::Dots],
            Surprise | Hiccup => &[FxKind::Bang],
            Yawn | Doze => &[FxKind::Zz],
            Dizzy => &[FxKind::Orbit],
            Hum | Reading => &[FxKind::Note, FxKind::Note, FxKind::Note],
            Bubble => &[FxKind::Bubble],
            Butterfly => &[FxKind::Butterfly],
            Wave => &[FxKind::Waves],
            Morning => &[FxKind::Sun],
            Captured => &[FxKind::Flash],
            _ => &[],
        }
    }

    /// Pebble's pose `p` of the way (0 to 1) through the gesture. The last 8% eases back to rest,
    /// so no gesture ends with Pebble left a little off.
    pub fn pose(self, p: f32) -> Pose {
        let mut r = self.raw_pose(p);
        r.rot = (r.rot + 180.0).rem_euclid(360.0) - 180.0; // a full spin ends at 0, not 360
        let keep = ((1.0 - p) / 0.08).clamp(0.0, 1.0);
        Pose {
            x: r.x * keep,
            y: r.y * keep,
            rot: r.rot * keep,
            sx: 1.0 + (r.sx - 1.0) * keep,
            sy: 1.0 + (r.sy - 1.0) * keep,
        }
    }

    fn raw_pose(self, p: f32) -> Pose {
        use std::f32::consts::PI;
        use Gesture::*;
        let sinp = (PI * p).sin();
        let ease = if p < 0.5 {
            2.0 * p * p
        } else {
            1.0 - (-2.0 * p + 2.0).powi(2) / 2.0
        };
        let bump = |c: f32| (-(((p - c) * 22.0).powi(2))).exp();
        let n = Pose::default();
        match self {
            Hop => Pose {
                y: -34.0 * 4.0 * p * (1.0 - p),
                sy: 1.0
                    - 0.14
                        * if p > 0.88 {
                            ((p - 0.88) / 0.12 * PI).sin()
                        } else {
                            0.0
                        },
                ..n
            },
            DoubleHop => Pose {
                y: -22.0 * (p * PI * 2.0).sin().abs(),
                ..n
            },
            Bounce => Pose {
                y: -14.0 * (p * PI * 3.0).sin().abs() * (1.0 - p),
                sy: 1.0 - 0.05 * (p * PI * 3.0).cos().abs() * (1.0 - p),
                ..n
            },
            Wiggle => Pose {
                rot: (p * 20.0).sin() * 9.0 * (1.0 - p),
                x: (p * 20.0).sin() * 3.0 * (1.0 - p),
                ..n
            },
            Giggle => Pose {
                rot: (p * 24.0).sin() * 4.0 * (1.0 - p),
                y: -3.0 * (p * 18.0).sin().abs(),
                ..n
            },
            Shiver => Pose {
                x: (p * 70.0).sin() * 1.8 * (1.0 - p),
                ..n
            },
            Shake => Pose {
                rot: (p * PI * 6.0).sin() * 11.0 * (1.0 - p),
                ..n
            },
            Spin => Pose {
                rot: 360.0 * ease,
                y: -6.0 * sinp,
                ..n
            },
            Roll => Pose {
                rot: 32.0 * sinp * (p * 6.0).sin(),
                x: 8.0 * (p * 6.0).sin() * sinp,
                ..n
            },
            Stretch | Morning => {
                let q = if self == Morning {
                    (p * 1.6).min(1.0)
                } else {
                    p
                };
                let s = (PI * q).sin();
                Pose {
                    sy: 1.0 + 0.16 * s,
                    sx: 1.0 - 0.07 * s,
                    y: -5.0 * s,
                    ..n
                }
            }
            Nod | Copied => Pose {
                y: 3.0 * (p * PI * 4.0).sin(),
                sy: 1.0 - 0.06 * (p * PI * 4.0).sin().abs(),
                ..n
            },
            Peekaboo => Pose {
                x: 120.0 * (sinp * 2.2).min(1.0),
                rot: 10.0 * sinp,
                ..n
            },
            Wink | Captured => Pose {
                rot: 6.0 * sinp,
                ..n
            },
            Hearts => Pose {
                sy: 1.0 + 0.03 * (p * 18.0).sin(),
                sx: 1.0 + 0.03 * (p * 18.0).sin(),
                ..n
            },
            Sparkle => Pose {
                rot: 4.0 * (p * 8.0).sin(),
                ..n
            },
            Curious => Pose {
                rot: 12.0 * sinp,
                ..n
            },
            Think => Pose {
                rot: 8.0 * sinp,
                ..n
            },
            Surprise => Pose {
                y: -16.0 * (-p * 7.0).exp() * (p * 12.0).min(1.0),
                sy: 1.0 + 0.05 * (-p * 6.0).exp(),
                ..n
            },
            Yawn => Pose {
                sy: 1.0 + 0.1 * sinp,
                y: -4.0 * sinp,
                ..n
            },
            Sigh => Pose {
                sy: 1.0 - 0.06 * sinp,
                y: 2.0 * sinp,
                ..n
            },
            Doze => Pose {
                sy: 0.95 - 0.01 * (p * 14.0).sin(),
                rot: -4.0 * (p * 3.0).min(1.0) * if p > 0.9 { 1.0 - (p - 0.9) * 10.0 } else { 1.0 },
                ..n
            },
            Sneeze => Pose {
                sy: if p < 0.55 {
                    1.0 + 0.1 * p * 1.8
                } else {
                    1.0 - 0.1 * (-(p - 0.55) * 10.0).exp()
                },
                x: if p > 0.55 {
                    -8.0 * (-(p - 0.55) * 9.0).exp()
                } else {
                    0.0
                },
                ..n
            },
            Hiccup => Pose {
                y: -9.0 * (bump(0.2) + bump(0.55) + bump(0.85)),
                ..n
            },
            Dizzy => Pose {
                rot: 14.0 * (p * 14.0).sin() * (1.0 - p),
                ..n
            },
            Hum => Pose {
                rot: 4.0 * (p * 9.0).sin(),
                y: -2.0 * (p * 9.0).sin().abs(),
                ..n
            },
            Reading => Pose {
                rot: 5.0 * (p * 11.0).sin(),
                y: -3.0 * (p * 11.0).sin().abs(),
                ..n
            },
            Stargaze => Pose {
                rot: -7.0 * sinp,
                ..n
            },
            Bubble => Pose {
                sx: 1.0 + 0.04 * (p * 2.0).min(1.0) * (1.0 - p),
                ..n
            },
            Butterfly => Pose {
                rot: 5.0 * (p * 7.0).sin(),
                ..n
            },
            Wave => Pose {
                rot: -10.0 * (p * 12.0).sin().abs() * (1.0 - p),
                ..n
            },
            Answer => {
                let q = (p * 2.4).min(1.0);
                Pose {
                    y: -22.0 * 4.0 * q * (1.0 - q),
                    ..n
                }
            }
            Error => Pose {
                x: (p * 55.0).sin() * 1.8 * (1.0 - p),
                sy: 1.0 - 0.04 * sinp,
                ..n
            },
            Thinking => Pose {
                rot: 5.0 * (p * 4.0).sin(),
                ..n
            },
            Listening => Pose {
                rot: -9.0 * (p * 5.0).min(1.0),
                x: -6.0 * (p * 5.0).min(1.0),
                ..n
            },
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pose {
    pub x: f32,
    pub y: f32,
    pub rot: f32,
    pub sx: f32,
    pub sy: f32,
}

impl Default for Pose {
    fn default() -> Self {
        Pose {
            x: 0.0,
            y: 0.0,
            rot: 0.0,
            sx: 1.0,
            sy: 1.0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TekoEvent {
    Answer,
    Error,
    Thinking,
    Listening,
    Reading,
    Copied,
    Captured,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum TimeOfDay {
    Morning,
    #[default]
    Day,
    Evening,
    Night,
}

impl TimeOfDay {
    pub fn from_hour(h: u32) -> TimeOfDay {
        match h {
            5..=9 => TimeOfDay::Morning,
            10..=17 => TimeOfDay::Day,
            18..=21 => TimeOfDay::Evening,
            _ => TimeOfDay::Night,
        }
    }
}

/// What the world is doing right now.
#[derive(Clone, Copy, Debug, Default)]
pub struct Input {
    /// Pointer position from Pebble's centre, in design pixels; None when it cannot be known.
    pub pointer: Option<(f32, f32)>,
    /// The person pressed the mouse on Pebble since the last tick.
    pub click: bool,
    pub tod: TimeOfDay,
    /// Days since some fixed day, to greet once a day.
    pub day: u32,
    /// Another mood (thinking, listening, ...) owns Pebble's face; life only moves it.
    pub mood_busy: bool,
    /// Milliseconds since the person last touched the keyboard or mouse.
    pub idle_ms: u64,
}

/// A small effect to draw: `kind` starts `delay_ms` from now and lasts `life_ms`, around
/// (`x`, `y`) design pixels from Pebble's centre.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FxSpawn {
    pub kind: FxKind,
    pub delay_ms: u32,
    pub life_ms: u32,
    pub x: f32,
    pub y: f32,
}

#[derive(Clone, Debug)]
pub struct Frame {
    pub pose: Pose,
    pub face: Face,
    pub eyes: (i8, i8),
    pub spawn: Vec<FxSpawn>,
    /// A gesture is playing (the window should keep ticking quickly).
    pub busy: bool,
    /// Float is on: the window keeps a slow tick for the bob.
    pub floating: bool,
}

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        ((self.0 >> 11) as f64 / (1u64 << 53) as f64) as f32
    }
    fn range(&mut self, a: f32, b: f32) -> f32 {
        a + self.next() * (b - a)
    }
    fn pick<T: Copy>(&mut self, items: &[T]) -> T {
        items[((self.next() * items.len() as f32) as usize).min(items.len() - 1)]
    }
}

pub struct Life {
    cfg: LifeConfig,
    on: BTreeSet<Behavior>,
    energy: u8,
    reduced: bool,
    rng: Rng,
    start: u64,
    blink_at: u64,
    blink_until: u64,
    double_pending: bool,
    look_at: u64,
    gesture_at: u64,
    current: Option<(Gesture, u64)>,
    eye: (f32, f32),
    eye_target: (f32, f32),
    tilt: f32,
    tilt_vel: f32,
    tilt_target: f32,
    last_tick: u64,
    last_pointer: u64,
    pointer_was: bool,
    clicks: Vec<u64>,
    greeted: Option<u32>,
    last_tod: TimeOfDay,
    napped: bool,
}

impl Life {
    /// `reduced`: Windows animations are off, so Pebble behaves like Calm.
    pub fn new(cfg: LifeConfig, now_ms: u64, seed: u64, reduced: bool) -> Life {
        let mut l = Life {
            on: BTreeSet::new(),
            energy: 0,
            reduced,
            rng: Rng(seed | 1),
            start: now_ms,
            blink_at: now_ms,
            blink_until: 0,
            double_pending: false,
            look_at: now_ms,
            gesture_at: now_ms,
            current: None,
            eye: (0.0, 0.0),
            eye_target: (0.0, 0.0),
            tilt: 0.0,
            tilt_vel: 0.0,
            tilt_target: 0.0,
            last_tick: now_ms,
            last_pointer: now_ms,
            pointer_was: false,
            clicks: Vec::new(),
            greeted: None,
            last_tod: TimeOfDay::Day,
            napped: false,
            cfg,
        };
        l.configure(l.cfg.clone(), now_ms);
        l
    }

    /// New settings: takes effect at once.
    pub fn configure(&mut self, cfg: LifeConfig, now: u64) {
        let calm = self.reduced || cfg.personality == Personality::Calm;
        self.on = if calm {
            [Behavior::Blink].into()
        } else {
            cfg.behaviors()
        };
        self.energy = if calm { 0 } else { cfg.energy() };
        self.cfg = cfg;
        self.current = None;
        self.blink_at = now + 700;
        self.gesture_at = now + 2500;
        self.look_at = now + 500;
        self.eye_target = (0.0, 0.0);
        self.tilt_target = 0.0;
    }

    fn calm(&self) -> bool {
        self.reduced || self.cfg.personality == Personality::Calm
    }

    fn has(&self, b: Behavior) -> bool {
        self.on.contains(&b)
    }

    fn blink_range(&self) -> (f32, f32) {
        if self.calm() {
            (20.0, 40.0)
        } else if self.cfg.personality == Personality::Sleepy {
            (3.5, 7.0)
        } else {
            let e = f32::from(self.energy);
            ((5.4 - 0.4 * e).max(1.4), (7.4 - 0.5 * e).max(2.6))
        }
    }

    fn gap_ms(&mut self) -> u64 {
        let base = 22.0 - f32::from(self.energy) * 2.0;
        (base * self.rng.range(0.7, 1.3) * 1000.0) as u64
    }

    /// The gestures that may start by themselves now.
    pub fn pool(&self, tod: TimeOfDay) -> Vec<Gesture> {
        use Gesture::*;
        let mut out = Vec::new();
        let mut add = |b: Behavior, g: &[Gesture]| {
            if self.on.contains(&b) {
                out.extend_from_slice(g);
            }
        };
        add(Behavior::Hop, &[Hop, DoubleHop, Bounce]);
        add(Behavior::Wiggle, &[Wiggle, Shiver, Shake]);
        add(Behavior::Spin, &[Spin, Roll]);
        add(Behavior::Stretch, &[Stretch, Nod, Peekaboo]);
        add(Behavior::Giggle, &[Giggle, Wink, Hearts, Sparkle]);
        add(Behavior::Think, &[Curious, Think, Surprise]);
        add(Behavior::Sleepy, &[Yawn, Sigh]);
        add(Behavior::Silly, &[Sneeze, Hiccup, Dizzy]);
        add(Behavior::Butterfly, &[Butterfly]);
        add(Behavior::Bubble, &[Bubble]);
        add(Behavior::Stars, &[Stargaze]);
        add(Behavior::Hum, &[Hum]);
        if tod == TimeOfDay::Night && self.has(Behavior::Clock) {
            out.extend_from_slice(&[Yawn, Yawn, Sigh, Doze]);
        }
        if self.cfg.personality == Personality::Sleepy && !self.calm() {
            out.extend_from_slice(&[Yawn, Sigh, Doze]);
        }
        if out.is_empty() && self.has(Behavior::Tilt) {
            out.push(Curious);
        }
        out
    }

    /// Plays `g` now (a demo button, a click, or something Teko did).
    pub fn play(&mut self, g: Gesture, now: u64) -> Vec<FxSpawn> {
        self.current = Some((g, now));
        self.spawn(g)
    }

    fn spawn(&mut self, g: Gesture) -> Vec<FxSpawn> {
        g.fx()
            .iter()
            .enumerate()
            .map(|(i, kind)| {
                let (x, y) = match kind {
                    FxKind::Heart | FxKind::Note => (self.rng.range(-30.0, 30.0), -30.0),
                    FxKind::Spark => (self.rng.range(-44.0, 44.0), self.rng.range(-72.0, -30.0)),
                    FxKind::Zz => (26.0, -30.0),
                    FxKind::Bang | FxKind::Dots => (30.0, -62.0),
                    FxKind::Sweat => (34.0, -34.0),
                    FxKind::Butterfly => (-100.0, -90.0),
                    FxKind::Bubble => (36.0, -14.0),
                    _ => (0.0, -50.0),
                };
                FxSpawn {
                    kind: *kind,
                    delay_ms: i as u32 * 260,
                    life_ms: match kind {
                        FxKind::Butterfly => 4000,
                        FxKind::Bubble => 2600,
                        FxKind::Zz => 2400,
                        FxKind::Flash => 260,
                        FxKind::Bang => 800,
                        FxKind::Sweat => 1100,
                        _ => 1500,
                    },
                    x,
                    y,
                }
            })
            .collect()
    }

    /// Teko did something: react if the person wants Pebble to.
    pub fn event(&mut self, e: TekoEvent, now: u64) -> Vec<FxSpawn> {
        if !self.has(Behavior::Teko) {
            return Vec::new();
        }
        let g = match e {
            TekoEvent::Answer => Gesture::Answer,
            TekoEvent::Error => Gesture::Error,
            TekoEvent::Thinking => Gesture::Thinking,
            TekoEvent::Listening => Gesture::Listening,
            TekoEvent::Reading => Gesture::Reading,
            TekoEvent::Copied => Gesture::Copied,
            TekoEvent::Captured => Gesture::Captured,
        };
        self.play(g, now)
    }

    #[cfg(test)]
    fn napped_for_test(&self) -> bool {
        self.napped
    }

    /// True when the pointer changes what Pebble does (so the window should look often).
    pub fn watches_pointer(&self) -> bool {
        self.has(Behavior::Notice) || self.has(Behavior::Poke)
    }

    /// The gesture playing, with how far through it is (0 to 1).
    pub fn playing(&self, now: u64) -> Option<(Gesture, f32)> {
        let (g, t0) = self.current?;
        let p = now.saturating_sub(t0) as f32 / g.duration_ms() as f32;
        (p < 1.0).then_some((g, p))
    }

    pub fn tick(&mut self, now: u64, input: &Input) -> Frame {
        let dt = (now.saturating_sub(self.last_tick) as f32 / 1000.0).clamp(0.0, 0.05);
        self.last_tick = now;
        let mut spawn = Vec::new();
        if self.playing(now).is_none() {
            self.current = None;
        }

        // the morning greeting, once a day, and when the clock says morning after something else
        if input.tod != self.last_tod {
            self.last_tod = input.tod;
        }
        if self.has(Behavior::Clock)
            && input.tod == TimeOfDay::Morning
            && self.greeted != Some(input.day)
            && self.current.is_none()
            && now > self.start + 3000
        {
            self.greeted = Some(input.day);
            spawn.extend(self.play(Gesture::Morning, now));
        }

        // a nap after five quiet minutes, a stretch when the person comes back
        if !self.calm() {
            if input.idle_ms > 300_000 && !self.napped && self.current.is_none() {
                self.napped = true;
                spawn.extend(self.play(Gesture::Doze, now));
            } else if input.idle_ms < 5_000 && self.napped {
                self.napped = false;
                spawn.extend(self.play(Gesture::Stretch, now));
            }
        }

        // clicks
        if input.click && self.has(Behavior::Poke) {
            self.clicks.retain(|c| now.saturating_sub(*c) < 1800);
            self.clicks.push(now);
            if self.clicks.len() >= 5 {
                self.clicks.clear();
                spawn.extend(self.play(Gesture::Dizzy, now));
            } else {
                let mut options = vec![Gesture::Giggle, Gesture::Wink];
                if self.has(Behavior::Hop) {
                    options.push(Gesture::Hop);
                }
                if self.has(Behavior::Wiggle) {
                    options.push(Gesture::Wiggle);
                }
                let g = self.rng.pick(&options);
                spawn.extend(self.play(g, now));
            }
        }

        // wave when the pointer comes back after a long time
        let near_now = input.pointer.is_some();
        if near_now
            && !self.pointer_was
            && now.saturating_sub(self.last_pointer) > 15_000
            && self.has(Behavior::Poke)
            && self.current.is_none()
        {
            spawn.extend(self.play(Gesture::Wave, now));
        }
        if near_now {
            self.last_pointer = now;
        }
        self.pointer_was = near_now;

        // blink
        let cannot_blink = self.playing(now).is_some_and(|(g, _)| {
            !matches!(g, Gesture::Curious | Gesture::Think) && g.face() != Face::Open
        });
        if self.has(Behavior::Blink) && now >= self.blink_at && !cannot_blink {
            self.blink_until = now + 120;
            if !self.double_pending && self.energy >= 4 && self.rng.next() < 0.17 {
                self.double_pending = true;
                self.blink_at = now + 260;
            } else {
                self.double_pending = false;
                let (lo, hi) = self.blink_range();
                self.blink_at = now + (self.rng.range(lo, hi) * 1000.0) as u64;
            }
        }

        // pointer attention
        let mut pointer_near = false;
        if self.has(Behavior::Notice) && self.current.is_none() {
            if let Some((dx, dy)) = input.pointer {
                let range = if self.has(Behavior::Follow) {
                    f32::MAX
                } else {
                    280.0
                };
                if dx.hypot(dy) < range {
                    pointer_near = true;
                    self.eye_target = ((dx / 60.0).clamp(-3.0, 3.0), (dy / 70.0).clamp(-2.0, 2.0));
                    self.tilt_target = (dx / 45.0).clamp(-9.0, 9.0);
                    self.look_at = now + 700;
                }
            }
        }

        // gestures by themselves
        if self.current.is_none() && now >= self.gesture_at && self.energy > 0 && !pointer_near {
            let pool = self.pool(input.tod);
            if !pool.is_empty() {
                let g = self.rng.pick(&pool);
                spawn.extend(self.play(g, now));
            }
            self.gesture_at = now + self.gap_ms();
        }

        // wandering eyes
        if self.current.is_none()
            && self.has(Behavior::Wander)
            && now >= self.look_at
            && !pointer_near
        {
            self.eye_target = (
                self.rng.pick(&[-3.0, -2.0, 0.0, 0.0, 2.0, 3.0]),
                self.rng.pick(&[-2.0, -1.0, 0.0, 0.0, 1.0, 2.0]),
            );
            self.tilt_target = if self.has(Behavior::Tilt) && self.rng.next() < 0.35 {
                self.rng.range(-1.0, 1.0) * if self.energy > 6 { 8.0 } else { 5.0 }
            } else {
                0.0
            };
            self.look_at = now + self.rng.range(1200.0, 3200.0) as u64;
        }

        // the playing gesture's pose and face
        let mut pose = Pose::default();
        let mut face = Face::Open;
        let mut eyes_override: Option<(f32, f32)> = None;
        if let Some((g, p)) = self.playing(now) {
            pose = g.pose(p);
            if !input.mood_busy {
                face = g.face();
            }
            eyes_override = g.eyes().map(|(x, y)| (f32::from(x), f32::from(y)));
            if g == Gesture::Thinking {
                eyes_override = Some((
                    (p * 12.0).cos().round() * 3.0,
                    (p * 12.0).sin().round() * 2.0,
                ));
            }
            if g == Gesture::Butterfly {
                // the eyes follow the butterfly's loop
                let a = p * std::f32::consts::TAU * 1.5;
                eyes_override = Some((a.cos() * 3.0, (a * 0.8).sin() * 2.0));
                pose.rot = a.cos() * 4.0;
            }
        }

        // baseline faces
        let night = input.tod == TimeOfDay::Night && self.has(Behavior::Clock) && !self.calm();
        if self.current.is_none()
            && face == Face::Open
            && (night || (self.cfg.personality == Personality::Sleepy && !self.calm()))
        {
            face = Face::Half;
        }

        // springs
        let target = eyes_override.unwrap_or(self.eye_target);
        let k = (dt * 14.0).min(1.0);
        self.eye = (
            self.eye.0 + (target.0 - self.eye.0) * k,
            self.eye.1 + (target.1 - self.eye.1) * k,
        );
        self.tilt_vel += ((self.tilt_target - self.tilt) * 90.0 - self.tilt_vel * 12.0) * dt;
        self.tilt += self.tilt_vel * dt;

        // float
        let t = now.saturating_sub(self.start) as f32 / 1000.0;
        let slow = if self.cfg.personality == Personality::Sleepy {
            1.4
        } else {
            1.0
        };
        // Each window update costs about half a millisecond of CPU, so the bob is small and slow
        // (about 3.5 one-pixel steps a second): alive, not busy.
        let amp = if !self.has(Behavior::Float) || self.calm() {
            0.0
        } else {
            match self.cfg.personality {
                Personality::Sleepy => 2.0,
                Personality::Showtime => 4.0,
                _ => 3.0,
            }
        };
        let tau = std::f32::consts::TAU;
        let bob = (t * tau / (3.4 * slow)).sin() * amp;
        // Float is a pure position change: the window moves the finished picture, with no redraw.
        let pose = Pose {
            x: pose.x,
            y: pose.y - bob,
            rot: pose.rot + self.tilt,
            sx: pose.sx,
            sy: pose.sy,
        };

        if now < self.blink_until && matches!(face, Face::Open | Face::Half) {
            face = Face::Shut;
        }
        Frame {
            pose,
            face,
            eyes: (self.eye.0.round() as i8, self.eye.1.round() as i8),
            spawn,
            busy: self.current.is_some(),
            floating: amp > 0.0,
        }
    }

    /// When Pebble must look again, if nothing is moving: the next blink, gesture or look.
    pub fn next_wake(&self, now: u64) -> u64 {
        let mut t = self.blink_at.min(self.blink_until.max(now));
        if self.has(Behavior::Blink) {
            t = t.min(self.blink_at);
        } else {
            t = u64::MAX;
        }
        if self.energy > 0 {
            t = t.min(self.gesture_at);
        }
        t.saturating_sub(now)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn life(p: Personality, seed: u64) -> Life {
        Life::new(
            LifeConfig {
                personality: p,
                ..Default::default()
            },
            0,
            seed,
            false,
        )
    }

    /// Runs `secs` seconds at 30 ticks a second; returns every gesture that started (with time).
    fn run(l: &mut Life, secs: u64, input: &Input) -> (Vec<(u64, Gesture)>, Vec<Frame>) {
        let (mut started, mut frames) = (Vec::new(), Vec::new());
        let mut last: Option<(Gesture, u64)> = None;
        for i in 0..secs * 30 {
            let now = i * 33;
            let f = l.tick(now, input);
            if let Some(c) = l.current {
                if last != Some(c) {
                    started.push((now, c.0));
                    last = Some(c);
                }
            }
            frames.push(f);
        }
        (started, frames)
    }

    #[test]
    fn calm_only_blinks_every_twenty_to_forty_seconds() {
        let mut l = life(Personality::Calm, 7);
        let (g, frames) = run(&mut l, 300, &Input::default());
        assert!(g.is_empty());
        let shut: Vec<usize> = frames
            .iter()
            .enumerate()
            .filter(|(i, f)| f.face == Face::Shut && (*i == 0 || frames[i - 1].face != Face::Shut))
            .map(|(i, _)| i)
            .collect();
        assert!(
            shut.len() >= 6 && shut.len() <= 16,
            "{} blinks in 300 s",
            shut.len()
        );
        for w in shut.windows(2) {
            let gap = (w[1] - w[0]) as f32 / 30.0;
            assert!((19.0..=41.0).contains(&gap), "{gap}");
        }
        assert!(frames
            .iter()
            .all(|f| f.pose == Pose { ..Pose::default() } && !f.floating));
    }

    #[test]
    fn windows_animations_off_forces_calm_for_every_personality() {
        let mut l = Life::new(
            LifeConfig {
                personality: Personality::Showtime,
                ..Default::default()
            },
            0,
            3,
            true,
        );
        let (g, frames) = run(&mut l, 120, &Input::default());
        assert!(g.is_empty() && frames.iter().all(|f| !f.floating && f.pose.y == 0.0));
    }

    #[test]
    fn playful_does_things_but_never_two_at_once_and_gaps_follow_energy() {
        let mut l = life(Personality::Playful, 11);
        let (g, _) = run(&mut l, 600, &Input::default());
        assert!(g.len() >= 20, "{} gestures in 10 minutes", g.len());
        for w in g.windows(2) {
            assert!(
                w[1].0 >= w[0].0 + w[0].1.duration_ms(),
                "{:?} then {:?} overlap",
                w[0],
                w[1]
            );
        }
        let mut showtime = life(Personality::Showtime, 11);
        let (more, _) = run(&mut showtime, 600, &Input::default());
        assert!(
            more.len() > g.len(),
            "showtime ({}) is busier than playful ({})",
            more.len(),
            g.len()
        );
        let mut sleepy = life(Personality::Sleepy, 11);
        let (fewer, _) = run(&mut sleepy, 600, &Input::default());
        assert!(fewer.len() < g.len());
    }

    #[test]
    fn only_switched_on_behaviours_ever_happen() {
        let cfg = LifeConfig {
            personality: Personality::Custom,
            custom: [Behavior::Blink, Behavior::Hop].into(),
            energy: 8,
        };
        let mut l = Life::new(cfg, 0, 5, false);
        let (g, _) = run(&mut l, 600, &Input::default());
        assert!(!g.is_empty());
        assert!(
            g.iter()
                .all(|(_, x)| matches!(x, Gesture::Hop | Gesture::DoubleHop | Gesture::Bounce)),
            "{g:?}"
        );
        let none = LifeConfig {
            personality: Personality::Custom,
            custom: BTreeSet::new(),
            energy: 8,
        };
        let mut l = Life::new(none, 0, 5, false);
        let (g, frames) = run(&mut l, 120, &Input::default());
        assert!(g.is_empty());
        assert!(
            frames.iter().all(|f| f.face == Face::Open && !f.floating),
            "a person can turn everything off"
        );
    }

    #[test]
    fn float_moves_pebble_a_few_pixels_and_never_more() {
        let mut l = life(Personality::Playful, 1);
        let (_, frames) = run(&mut l, 30, &Input::default());
        let plain: Vec<&Frame> = frames.iter().filter(|f| !f.busy).collect();
        assert!(plain.iter().any(|f| f.floating));
        let (lo, hi) = plain.iter().fold((f32::MAX, f32::MIN), |(l, h), f| {
            (l.min(f.pose.y), h.max(f.pose.y))
        });
        assert!(hi - lo > 3.0 && hi - lo < 14.0, "bob range {lo}..{hi}");
    }

    #[test]
    fn eyes_look_toward_the_pointer_and_clamp() {
        let mut l = life(Personality::Lively, 2);
        let input = Input {
            pointer: Some((200.0, -140.0)),
            ..Default::default()
        };
        let (_, frames) = run(&mut l, 5, &input);
        let f = frames.last().unwrap();
        assert_eq!(f.eyes, (3, -2), "right and up, clamped");
        let far = Input {
            pointer: Some((900.0, 0.0)),
            ..Default::default()
        };
        let mut l = life(Personality::Lively, 2);
        let (_, frames) = run(&mut l, 5, &far);
        assert_ne!(
            frames.last().unwrap().eyes,
            (3, 0),
            "beyond 280 px Lively does not notice"
        );
        let mut c = life(Personality::Curious, 2);
        let (_, frames) = run(&mut c, 5, &far);
        assert_eq!(
            frames.last().unwrap().eyes.0,
            3,
            "Curious follows it anywhere"
        );
    }

    #[test]
    fn a_click_gives_a_reaction_and_five_quick_clicks_make_it_dizzy() {
        let mut l = life(Personality::Playful, 9);
        l.tick(0, &Input::default());
        l.tick(
            40_000,
            &Input {
                click: true,
                ..Default::default()
            },
        );
        assert!(l.current.is_some_and(|(g, _)| matches!(
            g,
            Gesture::Giggle | Gesture::Wink | Gesture::Hop | Gesture::Wiggle
        )));
        let mut l = life(Personality::Playful, 9);
        for i in 0..5 {
            l.tick(
                50_000 + i * 200,
                &Input {
                    click: true,
                    ..Default::default()
                },
            );
        }
        assert_eq!(l.current.map(|c| c.0), Some(Gesture::Dizzy));
        let mut quiet = life(Personality::Calm, 9);
        quiet.tick(
            40_000,
            &Input {
                click: true,
                ..Default::default()
            },
        );
        assert!(quiet.current.is_none(), "Calm ignores clicks");
    }

    #[test]
    fn waving_when_the_pointer_returns_after_a_long_absence() {
        let mut l = life(Personality::Playful, 4);
        l.tick(
            0,
            &Input {
                pointer: Some((100.0, 0.0)),
                ..Default::default()
            },
        );
        l.tick(30_000, &Input::default());
        l.tick(
            31_000,
            &Input {
                pointer: Some((100.0, 0.0)),
                ..Default::default()
            },
        );
        assert_eq!(l.current.map(|c| c.0), Some(Gesture::Wave));
    }

    #[test]
    fn teko_events_react_only_when_allowed() {
        let mut l = life(Personality::Playful, 4);
        let fx = l.event(TekoEvent::Answer, 1000);
        assert_eq!(l.current.map(|c| c.0), Some(Gesture::Answer));
        assert_eq!(fx.len(), 2);
        let mut lively = life(Personality::Lively, 4);
        assert!(!lively.event(TekoEvent::Error, 1000).is_empty() || lively.current.is_some());
        let mut calm = life(Personality::Calm, 4);
        calm.event(TekoEvent::Answer, 1000);
        assert!(calm.current.is_none());
        let off = LifeConfig {
            personality: Personality::Custom,
            custom: [Behavior::Blink].into(),
            energy: 5,
        };
        let mut l = Life::new(off, 0, 4, false);
        l.event(TekoEvent::Answer, 1000);
        assert!(l.current.is_none(), "the Teko switch is off");
    }

    #[test]
    fn night_makes_heavy_eyelids_and_the_morning_is_greeted_once_a_day() {
        let mut l = life(Personality::Playful, 6);
        let night = Input {
            tod: TimeOfDay::Night,
            ..Default::default()
        };
        let (_, frames) = run(&mut l, 3, &night);
        assert!(frames.iter().any(|f| f.face == Face::Half));
        let mut l = life(Personality::Playful, 6);
        let morning = Input {
            tod: TimeOfDay::Morning,
            day: 100,
            ..Default::default()
        };
        let (g, _) = run(&mut l, 20, &morning);
        assert_eq!(
            g.iter().filter(|(_, x)| *x == Gesture::Morning).count(),
            1,
            "{g:?}"
        );
        let (g2, _) = run(
            &mut l,
            20,
            &Input {
                day: 100,
                ..morning
            },
        );
        assert_eq!(
            g2.iter().filter(|(_, x)| *x == Gesture::Morning).count(),
            0,
            "not again the same day"
        );
        let mut l = life(Personality::Calm, 6);
        let (g, _) = run(&mut l, 20, &morning);
        assert!(g.is_empty());
    }

    #[test]
    fn a_nap_after_five_quiet_minutes_and_a_stretch_on_return() {
        let mut l = life(Personality::Playful, 3);
        l.tick(0, &Input::default());
        l.tick(
            200_000,
            &Input {
                idle_ms: 200_000,
                ..Default::default()
            },
        );
        assert!(!l.napped_for_test());
        l.tick(
            301_000,
            &Input {
                idle_ms: 301_000,
                ..Default::default()
            },
        );
        assert_eq!(l.current.map(|c| c.0), Some(Gesture::Doze));
        l.tick(
            320_000,
            &Input {
                idle_ms: 320_000,
                ..Default::default()
            },
        );
        l.tick(
            330_000,
            &Input {
                idle_ms: 100,
                ..Default::default()
            },
        );
        assert_eq!(l.current.map(|c| c.0), Some(Gesture::Stretch));
        let mut calm = life(Personality::Calm, 3);
        calm.tick(
            301_000,
            &Input {
                idle_ms: 301_000,
                ..Default::default()
            },
        );
        assert!(calm.current.is_none());
    }

    #[test]
    fn time_of_day_from_the_hour() {
        let h = |x| TimeOfDay::from_hour(x);
        assert_eq!(
            (h(4), h(5), h(9), h(10), h(17), h(18), h(21), h(22), h(0)),
            (
                TimeOfDay::Night,
                TimeOfDay::Morning,
                TimeOfDay::Morning,
                TimeOfDay::Day,
                TimeOfDay::Day,
                TimeOfDay::Evening,
                TimeOfDay::Evening,
                TimeOfDay::Night,
                TimeOfDay::Night
            )
        );
    }

    #[test]
    fn every_gesture_is_finite_bounded_and_ends_where_it_began() {
        for g in Gesture::ALL {
            for i in 0..=100 {
                let p = g.pose(i as f32 / 100.0);
                assert!(
                    p.x.is_finite()
                        && p.y.is_finite()
                        && p.rot.is_finite()
                        && p.sx.is_finite()
                        && p.sy.is_finite(),
                    "{g:?}"
                );
                assert!(
                    p.x.abs() <= 125.0
                        && p.y.abs() <= 140.0
                        && p.sx > 0.7
                        && p.sx < 1.3
                        && p.sy > 0.7
                        && p.sy < 1.3,
                    "{g:?} {p:?}"
                );
            }
            let end = g.pose(1.0);
            assert!(
                end.y.abs() < 1.0
                    && end.x.abs() < 1.0
                    && end.rot.abs() < 1.0
                    && (end.sy - 1.0).abs() < 0.07,
                "{g:?} ends at {end:?}"
            );
            assert!(g.duration_ms() >= 600 && g.duration_ms() <= 5000);
        }
    }

    #[test]
    fn all_thirty_seven_gestures_exist_with_a_switch_and_a_face() {
        assert_eq!(Gesture::ALL.len(), 37);
        let mut seen = std::collections::HashSet::new();
        for g in Gesture::ALL {
            assert!(seen.insert(format!("{g:?}")));
            let _ = (g.behavior(), g.face(), g.fx());
        }
        assert_eq!(Behavior::ALL.len(), 21);
    }

    #[test]
    fn gesture_names_are_unique_and_round_trip() {
        let mut seen = std::collections::HashSet::new();
        for g in Gesture::ALL {
            assert!(seen.insert(g.name()), "{}", g.name());
            assert_eq!(Gesture::parse(g.name()), Some(g));
        }
        assert_eq!(Gesture::parse("Hop"), None);
        assert_eq!(Gesture::parse(""), None);
        assert_eq!(Gesture::parse("../x"), None);
    }

    #[test]
    fn playful_is_the_default_and_the_presets_match_the_design() {
        let c = LifeConfig::default();
        assert_eq!(c.personality, Personality::Playful);
        assert_eq!(c.energy(), 6);
        assert!(
            c.behaviors().contains(&Behavior::Hum) && !c.behaviors().contains(&Behavior::Butterfly)
        );
        assert_eq!(Personality::Showtime.preset().0.len(), 21);
        assert_eq!(Personality::Calm.preset(), (vec![Behavior::Blink], 0));
    }

    #[test]
    fn spawned_effects_carry_a_delay_and_a_life() {
        let mut l = life(Personality::Showtime, 1);
        let fx = l.play(Gesture::Hearts, 0);
        assert_eq!(fx.len(), 3);
        assert!(fx.windows(2).all(|w| w[1].delay_ms > w[0].delay_ms));
        assert!(fx.iter().all(|f| f.life_ms >= 800));
    }

    #[test]
    fn the_same_seed_gives_the_same_life() {
        let (a, _) = run(&mut life(Personality::Showtime, 77), 120, &Input::default());
        let (b, _) = run(&mut life(Personality::Showtime, 77), 120, &Input::default());
        assert_eq!(a, b);
    }

    #[test]
    fn settings_round_trip() {
        let c = LifeConfig {
            personality: Personality::Custom,
            custom: [Behavior::Hop, Behavior::Hum].into(),
            energy: 3,
        };
        let j = serde_json::to_string(&c).unwrap();
        assert_eq!(serde_json::from_str::<LifeConfig>(&j).unwrap(), c);
        assert_eq!(
            serde_json::from_str::<LifeConfig>("{}").unwrap(),
            LifeConfig::default()
        );
        assert!(j.contains("\"hop\"") && j.contains("\"custom\""));
    }
}
