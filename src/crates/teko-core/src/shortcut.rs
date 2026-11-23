//! Tap vs hold for the global shortcut. Times are milliseconds from any monotonic clock.

/// Released in under this many ms is a tap; held this long or more is a hold (push-to-talk).
pub const HOLD_MS: u64 = 250;
pub const DEFAULT: &str = "Ctrl+Shift+Space";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Gesture {
    Tap,
    HoldStart,
    HoldEnd,
}

#[derive(Debug, Default)]
pub struct TapHold {
    down_at: Option<u64>,
    holding: bool,
}

impl TapHold {
    pub const fn new() -> Self {
        Self {
            down_at: None,
            holding: false,
        }
    }

    /// The key went down. Repeats while it is already down are ignored.
    pub fn press(&mut self, now: u64) {
        if self.down_at.is_none() {
            (self.down_at, self.holding) = (Some(now), false);
        }
    }

    /// Call about HOLD_MS after a press: starts the hold if the same press is still down.
    /// A stale timer from an earlier press finds too little time and does nothing.
    pub fn tick(&mut self, now: u64) -> Option<Gesture> {
        match self.down_at {
            Some(t) if !self.holding && now.saturating_sub(t) >= HOLD_MS => {
                self.holding = true;
                Some(Gesture::HoldStart)
            }
            _ => None,
        }
    }

    /// The key went up.
    pub fn release(&mut self, now: u64) -> Vec<Gesture> {
        let Some(t) = self.down_at.take() else {
            return vec![]; // release without press (registered mid-hold)
        };
        if std::mem::take(&mut self.holding) {
            vec![Gesture::HoldEnd]
        } else if now.saturating_sub(t) < HOLD_MS {
            vec![Gesture::Tap]
        } else {
            // Long press whose timer has not fired yet: still a hold.
            vec![Gesture::HoldStart, Gesture::HoldEnd]
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Gesture::*;
    use super::*;

    #[test]
    fn quick_release_is_a_tap() {
        let mut c = TapHold::new();
        c.press(1000);
        assert_eq!(c.tick(1100), None);
        assert_eq!(c.release(1120), vec![Tap]);
    }

    #[test]
    fn boundary_249_is_tap_250_is_hold() {
        let mut c = TapHold::new();
        c.press(0);
        assert_eq!(c.release(249), vec![Tap]);
        c.press(1000);
        assert_eq!(c.tick(1250), Some(HoldStart));
        assert_eq!(c.release(1250), vec![HoldEnd]);
    }

    #[test]
    fn hold_starts_once_and_ends_on_release() {
        let mut c = TapHold::new();
        c.press(0);
        c.press(30); // key repeat
        assert_eq!(c.tick(260), Some(HoldStart));
        assert_eq!(c.tick(400), None);
        assert_eq!(c.release(2000), vec![HoldEnd]);
    }

    #[test]
    fn late_timer_still_reports_a_hold() {
        let mut c = TapHold::new();
        c.press(0);
        assert_eq!(c.release(300), vec![HoldStart, HoldEnd]);
    }

    #[test]
    fn stale_timer_from_an_earlier_tap_is_ignored() {
        let mut c = TapHold::new();
        c.press(0);
        assert_eq!(c.release(100), vec![Tap]);
        c.press(200);
        assert_eq!(c.tick(250), None, "first press's timer");
        assert_eq!(c.release(300), vec![Tap]);
    }

    #[test]
    fn release_without_press_does_nothing() {
        let mut c = TapHold::new();
        assert_eq!(c.release(5), vec![]);
        assert_eq!(c.tick(500), None);
    }
}
