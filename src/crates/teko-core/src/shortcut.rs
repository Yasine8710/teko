//! Tap vs hold for the global shortcut. Times are milliseconds from any monotonic clock.

/// Released in under this many ms is a tap; held this long or more is a hold (push-to-talk).
/// 250 ms was shorter than a normal three-key press, so taps became holds.
pub const HOLD_MS: u64 = 400;
/// A hold let go before this was too short to say anything: it counts as a tap (the menu).
pub const SHORT_HOLD_MS: u64 = 800;
pub const DEFAULT: &str = "Ctrl+Alt+Space";
/// The default before 0.4.0 (Orbit's is Ctrl+Alt+Space); a settings file that still holds it moves once.
pub const LEGACY_DEFAULT: &str = "Ctrl+Shift+Space";
/// Orbit's answer-box chords. They only act while the answer box is open, so no slot may take them.
pub const ANSWER_CHORDS: [(&str, &str); 4] = [
    ("Ctrl+Alt+C", "copy"),
    ("Ctrl+Alt+V", "replace"),
    ("Ctrl+Alt+D", "dismiss"),
    ("Ctrl+Alt+S", "settings"),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Slot {
    Main,
    Chat,
    Speak,
    Translate,
    Command,
    Find,
    Download,
    Dictate,
}

pub const SLOTS: [Slot; 8] = [
    Slot::Main,
    Slot::Chat,
    Slot::Speak,
    Slot::Translate,
    Slot::Command,
    Slot::Find,
    Slot::Download,
    Slot::Dictate,
];

/// Canonical spelling makes modifier order and aliases irrelevant to conflicts.
pub fn accelerator(value: &str, slot: Slot) -> Result<String, String> {
    let mut mods = [false; 4];
    let mut key = None;
    for part in value.split('+') {
        let part = part.trim().to_ascii_uppercase();
        let modifier = match part.as_str() {
            "CTRL" | "CONTROL" => Some(0),
            "ALT" => Some(1),
            "SHIFT" => Some(2),
            "WIN" | "SUPER" | "META" => Some(3),
            _ => None,
        };
        if let Some(i) = modifier {
            if mods[i] {
                return Err("Use each modifier only once.".into());
            }
            mods[i] = true;
        } else {
            let part = match part.as_str() {
                "ESC" => "ESCAPE".to_string(),
                "DEL" => "DELETE".to_string(),
                _ => part,
            };
            let function = part
                .strip_prefix('F')
                .and_then(|n| n.parse::<u8>().ok())
                .is_some_and(|n| (1..=24).contains(&n) && part == format!("F{n}"));
            let valid = (part.len() == 1 && part.as_bytes()[0].is_ascii_alphanumeric())
                || function
                || matches!(
                    part.as_str(),
                    "SPACE"
                        | "TAB"
                        | "ENTER"
                        | "ESCAPE"
                        | "BACKSPACE"
                        | "DELETE"
                        | "INSERT"
                        | "HOME"
                        | "END"
                        | "PAGEUP"
                        | "PAGEDOWN"
                        | "ARROWUP"
                        | "ARROWDOWN"
                        | "ARROWLEFT"
                        | "ARROWRIGHT"
                        | "COMMA"
                        | "PERIOD"
                        | "SLASH"
                        | "BACKSLASH"
                        | "SEMICOLON"
                        | "QUOTE"
                        | "BRACKETLEFT"
                        | "BRACKETRIGHT"
                        | "MINUS"
                        | "EQUAL"
                        | "BACKQUOTE"
                );
            if !valid || key.replace((part, function)).is_some() {
                return Err("Choose one letter, number, function key or navigation key.".into());
            }
        }
    }
    let (key, function) = key.ok_or("Add a key after the modifiers.")?;
    if !mods.iter().any(|m| *m) && !(slot == Slot::Chat && function) {
        return Err("Hold Ctrl, Alt, Shift or Win with the key.".into());
    }
    let mut parts: Vec<&str> = ["CTRL", "ALT", "SHIFT", "SUPER"]
        .into_iter()
        .zip(mods)
        .filter_map(|(name, used)| used.then_some(name))
        .collect();
    parts.push(&key);
    let canonical = parts.join("+");
    if [
        "CTRL+C",
        "CTRL+V",
        "CTRL+X",
        "CTRL+Z",
        "ALT+F4",
        "SUPER+L",
        "CTRL+ALT+DELETE",
        "CTRL+SHIFT+ESCAPE",
    ]
    .contains(&canonical.as_str())
    {
        return Err("That shortcut is reserved by Windows. Choose another.".into());
    }
    if let Some((chord, what)) = ANSWER_CHORDS
        .iter()
        .find(|(chord, _)| chord.to_ascii_uppercase() == canonical)
    {
        return Err(format!(
            "{chord} is {what} in the answer box. Choose another."
        ));
    }
    Ok(canonical)
}

pub fn validate_all(values: [&str; 8]) -> Result<(), String> {
    let mut seen = Vec::new();
    for (slot, value) in SLOTS.into_iter().zip(values) {
        let value = accelerator(value, slot)?;
        if seen.contains(&value) {
            return Err("Choose a different shortcut for each action.".into());
        }
        seen.push(value);
    }
    Ok(())
}

/// One notification for every shortcut that failed at start, instead of one each.
pub fn conflict_notice(failed: &[&str]) -> Option<String> {
    match failed {
        [] => None,
        [one] => Some(format!(
            "1 shortcut is used by another app: {one}. Change it in Settings > Shortcuts."
        )),
        many => Some(format!(
            "{} shortcuts are used by other apps: {}. Change them in Settings > Shortcuts.",
            many.len(),
            many.join(", ")
        )),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Gesture {
    Tap,
    HoldStart,
    HoldEnd,
    /// A hold too short to speak in: drop the recording, nothing is sent (a Tap follows).
    HoldCancel,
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
        let held = now.saturating_sub(t);
        if std::mem::take(&mut self.holding) {
            if held < SHORT_HOLD_MS {
                vec![Gesture::HoldCancel, Gesture::Tap]
            } else {
                vec![Gesture::HoldEnd]
            }
        } else if held < SHORT_HOLD_MS {
            // Under HOLD_MS, or a long press whose timer has not fired yet but too short to speak.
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
    fn boundary_399_is_tap_400_is_hold() {
        let mut c = TapHold::new();
        c.press(0);
        assert_eq!(c.release(399), vec![Tap]);
        c.press(1000);
        assert_eq!(c.tick(1399), None);
        assert_eq!(c.tick(1400), Some(HoldStart));
        assert_eq!(c.release(1800), vec![HoldEnd]);
    }

    #[test]
    fn a_slow_press_too_short_to_speak_is_a_tap() {
        let mut c = TapHold::new();
        c.press(0);
        assert_eq!(c.tick(400), Some(HoldStart));
        assert_eq!(c.release(799), vec![HoldCancel, Tap]);
        c.press(1000);
        assert_eq!(c.release(1500), vec![Tap], "timer not fired yet");
    }

    #[test]
    fn hold_starts_once_and_ends_on_release() {
        let mut c = TapHold::new();
        c.press(0);
        c.press(30); // key repeat
        assert_eq!(c.tick(410), Some(HoldStart));
        assert_eq!(c.tick(600), None);
        assert_eq!(c.release(2000), vec![HoldEnd]);
    }

    #[test]
    fn late_timer_still_reports_a_hold() {
        let mut c = TapHold::new();
        c.press(0);
        assert_eq!(c.release(900), vec![HoldStart, HoldEnd]);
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

#[cfg(test)]
mod accelerator_tests {
    use super::*;
    #[test]
    fn modifiers_and_keys() {
        for value in ["Ctrl+A", "Alt+1", "Shift+Space", "Win+Home", "Ctrl+Alt+F24"] {
            assert!(accelerator(value, Slot::Main).is_ok(), "{value}");
        }
        for value in [
            "",
            "A",
            "1",
            "Space",
            "Ctrl",
            "Ctrl+",
            "Ctrl+A+B",
            "Ctrl+Ctrl+A",
            "Ctrl+Nope",
            "Ctrl+F25",
            "Ctrl+F01",
        ] {
            assert!(accelerator(value, Slot::Main).is_err(), "{value}");
        }
    }
    #[test]
    fn function_keys_only_stand_alone_for_chat() {
        for slot in SLOTS {
            assert_eq!(accelerator("F8", slot).is_ok(), slot == Slot::Chat);
        }
    }
    #[test]
    fn reserved_shortcuts_and_aliases() {
        for value in [
            "Ctrl+C",
            "Ctrl+V",
            "Ctrl+X",
            "Ctrl+Z",
            "Alt+F4",
            "Win+L",
            "Ctrl+Alt+Delete",
            "Ctrl+Shift+Esc",
            "shift+control+Escape",
            "META+l",
        ] {
            assert!(accelerator(value, Slot::Chat).is_err(), "{value}");
        }
        assert!(accelerator("Ctrl+Shift+C", Slot::Main).is_ok());
    }
    #[test]
    fn answer_box_chords_are_not_bindable_in_any_spelling() {
        for (chord, _) in ANSWER_CHORDS {
            for slot in SLOTS {
                assert!(accelerator(chord, slot).is_err(), "{chord}");
            }
        }
        assert!(accelerator("control+alt+v", Slot::Main).is_err());
        assert!(accelerator("Alt+Ctrl+d", Slot::Speak).is_err());
        // Orbit's other defaults stay allowed
        for value in ["Ctrl+Alt+Space", "Ctrl+Alt+R", "Ctrl+Alt+T"] {
            assert!(accelerator(value, Slot::Main).is_ok(), "{value}");
        }
    }
    #[test]
    fn startup_conflicts_make_one_notice_listing_them_all() {
        assert_eq!(conflict_notice(&[]), None);
        assert_eq!(
            conflict_notice(&["Ctrl+Alt+R"]).unwrap(),
            "1 shortcut is used by another app: Ctrl+Alt+R. Change it in Settings > Shortcuts."
        );
        assert_eq!(
            conflict_notice(&["Ctrl+Alt+R", "Ctrl+Alt+T", "Ctrl+Alt+J"]).unwrap(),
            "3 shortcuts are used by other apps: Ctrl+Alt+R, Ctrl+Alt+T, Ctrl+Alt+J. Change them in Settings > Shortcuts."
        );
    }
    #[test]
    fn the_default_matches_orbit() {
        assert_eq!(DEFAULT, "Ctrl+Alt+Space");
        assert!(accelerator(DEFAULT, Slot::Main).is_ok());
    }
    #[test]
    fn duplicate_shortcuts_use_canonical_spelling() {
        assert!(validate_all([
            DEFAULT,
            "Ctrl+Alt+Q",
            "Ctrl+Alt+R",
            "Ctrl+Alt+T",
            "Ctrl+Alt+G",
            "Ctrl+Alt+F",
            "Ctrl+Alt+J",
            "Ctrl+Alt+M"
        ])
        .is_ok());
        for i in 1..8 {
            let mut values = [
                DEFAULT,
                "Ctrl+Alt+Q",
                "Ctrl+Alt+R",
                "Ctrl+Alt+T",
                "Ctrl+Alt+G",
                "Ctrl+Alt+F",
                "Ctrl+Alt+J",
                "Ctrl+Alt+M",
            ];
            values[i] = "alt+control+space";
            assert!(validate_all(values).is_err());
        }
        assert_eq!(
            accelerator("Win+Q", Slot::Main),
            accelerator("Super+Q", Slot::Main)
        );
    }
}
