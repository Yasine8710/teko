//! The shortcut cheat sheet (#76): holding Ctrl+Alt alone for about a second shows every Teko
//! shortcut beside Kumo; letting go hides it. Pressing any other key (a real shortcut) cancels it.

use crate::settings::Settings;

/// How long Ctrl+Alt must be held alone before the sheet shows.
pub const HOLD_MS: u64 = 1000;

/// The rows of the sheet: an i18n id and the person's current shortcut, in menu order. Shortcuts
/// Teko does not hold (their feature is off) are left out.
pub fn rows(s: &Settings) -> Vec<(&'static str, String)> {
    use crate::shortcut::Slot;
    s.active_shortcuts()
        .into_iter()
        .filter(|(_, k)| !k.trim().is_empty())
        .map(|(slot, k)| {
            let id = match slot {
                Slot::Main => "sheet.ask",
                Slot::Chat => "sheet.chat",
                Slot::Speak => "sheet.speak",
                Slot::Translate => "sheet.translate",
                Slot::Command => "sheet.command",
                Slot::Find => "sheet.find",
                Slot::Download => "sheet.brook",
                Slot::Dictate => "sheet.dictate",
            };
            (id, k.to_string())
        })
        .collect()
}

/// Turns "only Ctrl+Alt is down" samples into show and hide.
#[derive(Debug, Default)]
pub struct Hold {
    since: Option<u64>,
    /// Another key went down during this hold: no sheet until Ctrl+Alt are let go.
    spoiled: bool,
    shown: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Change {
    Show,
    Hide,
}

impl Hold {
    /// `ctrl_alt`: Ctrl and Alt are down. `other`: any other key is down too.
    pub fn sample(&mut self, now: u64, ctrl_alt: bool, other: bool) -> Option<Change> {
        if !ctrl_alt {
            let was = self.shown;
            *self = Hold::default();
            return was.then_some(Change::Hide);
        }
        if other {
            self.spoiled = true;
            if self.shown {
                self.shown = false;
                return Some(Change::Hide);
            }
            return None;
        }
        let since = *self.since.get_or_insert(now);
        if !self.spoiled && !self.shown && now.saturating_sub(since) >= HOLD_MS {
            self.shown = true;
            return Some(Change::Show);
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_follow_the_settings_and_skip_what_is_off() {
        let mut s = Settings::default();
        let r = rows(&s);
        assert_eq!(r[0], ("sheet.ask", s.shortcut.clone()));
        assert_eq!(r.len(), 4, "menu, chat, voice command, Finder");
        s.speak_shortcut_on = true;
        assert!(rows(&s).contains(&("sheet.speak", "Ctrl+Alt+R".into())));
        s.find_enabled = false;
        s.chat_shortcut = "Ctrl+Shift+K".into();
        let r = rows(&s);
        assert_eq!(r.len(), 4);
        assert!(r.contains(&("sheet.chat", "Ctrl+Shift+K".into())));
        assert!(!r.iter().any(|(id, _)| *id == "sheet.find"));
    }

    #[test]
    fn a_one_second_hold_shows_and_letting_go_hides() {
        let mut h = Hold::default();
        assert_eq!(h.sample(0, true, false), None);
        assert_eq!(h.sample(900, true, false), None);
        assert_eq!(h.sample(1000, true, false), Some(Change::Show));
        assert_eq!(h.sample(1500, true, false), None);
        assert_eq!(h.sample(1600, false, false), Some(Change::Hide));
        assert_eq!(h.sample(1700, false, false), None);
    }

    #[test]
    fn using_a_real_shortcut_never_shows_it() {
        let mut h = Hold::default();
        h.sample(0, true, false);
        assert_eq!(h.sample(300, true, true), None, "Ctrl+Alt+Space pressed");
        assert_eq!(h.sample(2000, true, false), None, "still the same hold");
        h.sample(2100, false, false);
        h.sample(3000, true, false);
        assert_eq!(
            h.sample(4000, true, false),
            Some(Change::Show),
            "a fresh hold works"
        );
        assert_eq!(h.sample(4100, true, true), Some(Change::Hide));
    }
}
