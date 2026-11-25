//! Local privacy guard, not a Windows security boundary.
use crate::dock::Rect;
use ring::{
    pbkdf2,
    rand::{SecureRandom, SystemRandom},
};
use serde::{Deserialize, Serialize};
use std::num::NonZeroU32;

const ROUNDS: NonZeroU32 = NonZeroU32::new(600_000).unwrap();
const PREFIX: &str = "veil1$";
pub const MAX_CODE_BYTES: usize = 1024;

pub fn valid_code(code: &str) -> bool {
    code.len() <= MAX_CODE_BYTES && code.chars().take(4).count() == 4
}

/// PBKDF2-HMAC-SHA256, a fresh 128-bit OS salt, and a versioned fixed work factor.
pub fn hash_code(code: &str) -> Result<String, &'static str> {
    if !valid_code(code) {
        return Err("Code must contain at least 4 characters and at most 1024 bytes");
    }
    let mut salt = [0; 16];
    SystemRandom::new()
        .fill(&mut salt)
        .map_err(|_| "OS randomness unavailable")?;
    let mut hash = [0; 32];
    pbkdf2::derive(
        pbkdf2::PBKDF2_HMAC_SHA256,
        ROUNDS,
        &salt,
        code.as_bytes(),
        &mut hash,
    );
    let hex: String = salt
        .iter()
        .chain(hash.iter())
        .map(|b| format!("{b:02x}"))
        .collect();
    Ok(format!("{PREFIX}{hex}"))
}

fn decode(encoded: &str) -> Option<[u8; 48]> {
    if encoded.len() != PREFIX.len() + 96 {
        return None;
    }
    let hex = encoded.strip_prefix(PREFIX)?.as_bytes();
    let digit = |b| match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        _ => None,
    };
    let mut bytes = [0; 48];
    for (out, pair) in bytes.iter_mut().zip(hex.as_chunks::<2>().0) {
        *out = digit(pair[0])? * 16 + digit(pair[1])?;
    }
    Some(bytes)
}

/// ring performs the fixed-length derived-key comparison in constant time.
/// Invalid formats and out-of-policy inputs are rejected before expensive work.
pub fn verify_code(code: &str, encoded: &str) -> bool {
    if !valid_code(code) {
        return false;
    }
    let Some(bytes) = decode(encoded) else {
        return false;
    };
    pbkdf2::verify(
        pbkdf2::PBKDF2_HMAC_SHA256,
        ROUNDS,
        &bytes[..16],
        code.as_bytes(),
        &bytes[16..],
    )
    .is_ok()
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    #[default]
    Full,
    Region,
}

/// Half-open rectangles; inverted or empty rectangles have no intersection.
pub fn clamp(region: Rect, monitor: Rect) -> Option<Rect> {
    let r = Rect {
        left: region.left.max(monitor.left),
        top: region.top.max(monitor.top),
        right: region.right.min(monitor.right),
        bottom: region.bottom.min(monitor.bottom),
    };
    (r.left < r.right && r.top < r.bottom).then_some(r)
}

pub fn split(region: Rect, monitors: &[Rect]) -> Vec<Rect> {
    monitors.iter().filter_map(|&m| clamp(region, m)).collect()
}

#[derive(Clone, Debug, Default)]
pub struct AttemptLimiter {
    failures: u8,
    level: u8,
    last: u64,
    until: Option<u64>,
}

impl AttemptLimiter {
    /// Inject monotonic seconds. Backwards clocks cannot shorten a lockout.
    /// An unrepresentable deadline fails closed at u64::MAX.
    pub fn locked_until(&mut self, now: u64) -> Option<u64> {
        self.last = self.last.max(now);
        if self.until.is_some_and(|t| t != u64::MAX && self.last >= t) {
            self.until = None;
        }
        self.until
    }

    /// Returns false when the attempt was refused or failed.
    pub fn attempt(&mut self, correct: bool, now: u64) -> bool {
        if self.locked_until(now).is_some() {
            return false;
        }
        if correct {
            self.failures = 0;
            self.level = 0;
            return true;
        }
        self.failures += 1;
        if self.failures == 5 {
            self.failures = 0;
            let delay = (30u64 << self.level).min(600);
            self.level = (self.level + 1).min(5);
            self.until = Some(self.last.saturating_add(delay));
        }
        false
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum State {
    #[default]
    Idle,
    Veiled {
        mode: Mode,
        region: Option<Rect>,
    },
    LockedOut {
        mode: Mode,
        region: Option<Rect>,
        until: u64,
    },
}

#[derive(Default)]
pub struct Veil {
    state: State,
    limiter: AttemptLimiter,
    hash: String,
}

impl Veil {
    pub fn state(&self) -> State {
        self.state
    }

    pub fn enter(&mut self, mode: Mode, region: Option<Rect>, hash: &str) -> bool {
        if self.state != State::Idle || decode(hash).is_none() {
            return false;
        }
        let region = match mode {
            Mode::Full => None,
            Mode::Region => match region.filter(|r| r.left < r.right && r.top < r.bottom) {
                Some(r) => Some(r),
                None => return false,
            },
        };
        self.hash = hash.into();
        self.state = State::Veiled { mode, region };
        true
    }

    pub fn tick(&mut self, now: u64) {
        if self.limiter.locked_until(now).is_none() {
            if let State::LockedOut { mode, region, .. } = self.state {
                self.state = State::Veiled { mode, region };
            }
        }
    }

    pub fn unlock(&mut self, code: &str, now: u64) -> bool {
        self.tick(now);
        let State::Veiled { mode, region } = self.state else {
            return false;
        };
        if self.limiter.attempt(verify_code(code, &self.hash), now) {
            self.state = State::Idle;
            self.hash.clear();
            return true;
        }
        if let Some(until) = self.limiter.locked_until(now) {
            self.state = State::LockedOut {
                mode,
                region,
                until,
            };
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn policy_and_malformed_hashes() {
        for code in ["", "123", &"x".repeat(MAX_CODE_BYTES + 1)] {
            assert!(!valid_code(code));
            assert!(hash_code(code).is_err());
            assert!(!verify_code(code, ""));
        }
        assert!(valid_code("\u{e9}\u{732b}\u{1f980}a"));
        assert!(valid_code(&"x".repeat(MAX_CODE_BYTES)));
        for bad in [
            "",
            "veil2$",
            &format!("veil1${}", "z".repeat(96)),
            &format!("veil1${}", "\u{e9}".repeat(48)),
        ] {
            assert!(!verify_code("1234", bad));
        }
    }

    #[test]
    fn salted_hash_round_trip() {
        let a = hash_code("\u{e9}\u{732b}\u{1f980}a").unwrap();
        let b = hash_code("\u{e9}\u{732b}\u{1f980}a").unwrap();
        assert_ne!(a, b);
        assert!(verify_code("\u{e9}\u{732b}\u{1f980}a", &a));
        assert!(!verify_code("\u{e9}\u{732b}\u{1f980}b", &a));
        let mut altered = a.into_bytes();
        let last = altered.last_mut().unwrap();
        *last = if *last == b'0' { b'1' } else { b'0' };
        assert!(!verify_code(
            "\u{e9}\u{732b}\u{1f980}a",
            &String::from_utf8(altered).unwrap()
        ));
    }

    #[test]
    fn lockout_escalates_caps_and_resets() {
        let mut l = AttemptLimiter::default();
        let mut now = 100;
        for delay in [30, 60, 120, 240, 480, 600, 600] {
            for _ in 0..4 {
                assert!(!l.attempt(false, now));
                assert_eq!(l.locked_until(now), None);
            }
            assert!(!l.attempt(false, now));
            assert_eq!(l.locked_until(now), Some(now + delay));
            assert!(!l.attempt(true, now + delay - 1));
            assert_eq!(l.locked_until(0), Some(now + delay));
            now += delay;
            assert_eq!(l.locked_until(now), None);
        }
        assert!(l.attempt(true, now));
        for _ in 0..5 {
            l.attempt(false, now);
        }
        assert_eq!(l.locked_until(now), Some(now + 30));
    }

    #[test]
    fn extreme_clock_does_not_overflow() {
        let mut l = AttemptLimiter::default();
        for _ in 0..5 {
            l.attempt(false, u64::MAX - 1);
        }
        assert_eq!(l.locked_until(0), Some(u64::MAX));
        assert!(!l.attempt(true, u64::MAX));
    }

    #[test]
    fn geometry_handles_gaps_negative_and_extreme_coordinates() {
        let a = Rect {
            left: -100,
            top: -100,
            right: 0,
            bottom: 100,
        };
        let b = Rect {
            left: 10,
            top: 0,
            right: 100,
            bottom: 100,
        };
        let all = Rect {
            left: i32::MIN,
            top: i32::MIN,
            right: i32::MAX,
            bottom: i32::MAX,
        };
        assert_eq!(split(all, &[a, b]), vec![a, b]);
        assert_eq!(clamp(a, b), None);
        assert!(split(all, &[]).is_empty());
        assert_eq!(clamp(Rect { right: -101, ..a }, all), None);
        assert_eq!(clamp(Rect { right: -100, ..a }, all), None);
        assert_eq!(
            clamp(Rect { left: -50, ..all }, a),
            Some(Rect { left: -50, ..a })
        );
    }

    #[test]
    fn state_preserves_region_during_lockout() {
        let hash = hash_code("1234").unwrap();
        let mut v = Veil::default();
        let r = Rect {
            left: 0,
            top: 0,
            right: 10,
            bottom: 10,
        };
        assert!(!v.unlock("1234", 0));
        assert!(!v.enter(Mode::Full, None, ""));
        assert!(!v.enter(Mode::Region, None, &hash));
        assert!(!v.enter(Mode::Region, Some(Rect { right: 0, ..r }), &hash));
        assert!(v.enter(Mode::Region, Some(r), &hash));
        assert!(!v.enter(Mode::Full, None, &hash));
        for _ in 0..5 {
            assert!(!v.unlock("", 10));
        }
        assert_eq!(
            v.state(),
            State::LockedOut {
                mode: Mode::Region,
                region: Some(r),
                until: 40
            }
        );
        assert!(!v.unlock("1234", 39));
        v.tick(0);
        assert!(matches!(v.state(), State::LockedOut { .. }));
        v.tick(40);
        assert_eq!(
            v.state(),
            State::Veiled {
                mode: Mode::Region,
                region: Some(r)
            }
        );
        assert!(v.unlock("1234", 40));
        assert_eq!(v.state(), State::Idle);
        assert!(v.enter(Mode::Full, Some(r), &hash));
        assert_eq!(
            v.state(),
            State::Veiled {
                mode: Mode::Full,
                region: None
            }
        );
    }

    #[test]
    fn settings_default_and_round_trip() {
        let s: crate::settings::Settings = serde_json::from_str("{}").unwrap();
        assert_eq!(s.veil_shortcut, "Ctrl+Alt+L");
        assert!(s.veil_code_hash.is_empty());
        assert_eq!(s.veil_mode, Mode::Full);
        assert!(!s.veil_lock_windows);
        let s = crate::settings::Settings {
            veil_mode: Mode::Region,
            veil_code_hash: "stored".into(),
            veil_lock_windows: true,
            ..s
        };
        assert_eq!(
            serde_json::from_str::<crate::settings::Settings>(&serde_json::to_string(&s).unwrap())
                .unwrap(),
            s
        );
        assert!(
            serde_json::from_str::<crate::settings::Settings>(r#"{"veil_mode":"other"}"#).is_err()
        );
    }
}
