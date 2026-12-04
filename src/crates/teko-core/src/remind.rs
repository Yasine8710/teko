//! Voice reminders: "remind me to call Karim at 6", "when I open VS Code, show my todo".
//! Kept in `%APPDATA%\Teko\reminders.json`; the app checks them every few seconds and shows the
//! due ones on the PC (and the phone when the Telegram link is on).

use serde::{Deserialize, Serialize};

const DAY: i64 = 24 * 3600;
/// Reminders kept at once; the oldest goes when a new one would pass it.
pub const MAX: usize = 50;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reminder {
    pub id: u64,
    pub text: String,
    /// When it is due, Unix seconds. None for an app reminder.
    #[serde(default)]
    pub at: Option<i64>,
    /// The program as the person said it ("VS Code"): due when it is the window in front.
    #[serde(default)]
    pub app: Option<String>,
    /// A saved routine to run instead of showing the text (#124).
    #[serde(default)]
    pub routine: Option<String>,
    /// Comes back every day at the same time.
    #[serde(default)]
    pub daily: bool,
}

/// The next time `hh:mm` (24 h, local) comes, as Unix seconds. `now` is Unix seconds and
/// `now_of_day` the local seconds since midnight at that moment. A time that is now or past
/// today is tomorrow's.
pub fn next_at(now: i64, now_of_day: i64, hhmm: &str) -> Option<i64> {
    let (h, m) = hhmm.trim().split_once(':')?;
    let (h, m): (i64, i64) = (h.trim().parse().ok()?, m.trim().parse().ok()?);
    if !(0..24).contains(&h) || !(0..60).contains(&m) {
        return None;
    }
    let mut wait = h * 3600 + m * 60 - now_of_day;
    if wait <= 0 {
        wait += DAY;
    }
    Some(now + wait)
}

fn fold(s: &str) -> String {
    s.to_lowercase()
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { ' ' })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// Whether the window in front is the program the person named. `exe` is its file name
/// ("Code.exe"), `title` its window title ("notes.md - Visual Studio Code").
/// shortcut: matches names by words (exe stem or the title's last part); a program whose exe
/// and title share no word with what was said ("Word" is WINWORD.EXE + "Document1 - Word" works,
/// a renamed exe does not) is missed; upgrade to the Start menu app list if that comes up.
pub fn app_in_front(said: &str, exe: &str, title: &str) -> bool {
    let said = fold(said);
    if said.is_empty() {
        return false;
    }
    let stem = fold(exe.rsplit_once('.').map_or(exe, |(s, _)| s));
    let app_part = fold(title.rsplit(" - ").next().unwrap_or(""));
    let words: Vec<&str> = said.split(' ').collect();
    (!stem.is_empty() && (stem == said || words.contains(&stem.as_str())))
        || (!app_part.is_empty() && (app_part == said || app_part.ends_with(&format!(" {said}"))))
}

/// The reminders due now: time reached, or their program in front. They are taken out of `list`.
pub fn take_due(list: &mut Vec<Reminder>, now: i64, exe: &str, title: &str) -> Vec<Reminder> {
    let due = |r: &Reminder| {
        r.at.is_some_and(|t| t <= now)
            || r.app
                .as_deref()
                .is_some_and(|a| app_in_front(a, exe, title))
    };
    let (out, mut keep): (Vec<_>, Vec<_>) = list.drain(..).partition(due);
    // A daily one stays, set to its next time after now.
    for r in out.iter().filter(|r| r.daily) {
        if let Some(mut at) = r.at {
            while at <= now {
                at += DAY;
            }
            keep.push(Reminder {
                at: Some(at),
                ..r.clone()
            });
        }
    }
    *list = keep;
    out
}

/// Adds `r` with the next id; the oldest goes past MAX.
pub fn add(list: &mut Vec<Reminder>, mut r: Reminder) -> u64 {
    r.id = list.iter().map(|x| x.id).max().unwrap_or(0) + 1;
    let id = r.id;
    list.push(r);
    if list.len() > MAX {
        list.remove(0);
    }
    id
}

/// What the person sees: "Call Karim at 18:00" / "Show my todo when VS Code is open".
pub fn describe(r: &Reminder, hhmm: Option<&str>) -> String {
    match (&r.app, hhmm) {
        (Some(a), _) => format!("{} when {a} is open", r.text),
        (None, Some(t)) => format!("{} at {t}", r.text),
        (None, None) => r.text.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_time_later_today_is_today_and_a_past_one_is_tomorrow() {
        // 10:00 local.
        let (now, of_day) = (1_000_000, 10 * 3600);
        assert_eq!(next_at(now, of_day, "18:00"), Some(now + 8 * 3600));
        assert_eq!(next_at(now, of_day, "9:30"), Some(now + DAY - 1800));
        assert_eq!(next_at(now, of_day, "10:00"), Some(now + DAY));
        assert_eq!(next_at(now, of_day, "00:05"), Some(now + 14 * 3600 + 300));
        for bad in ["24:00", "6", "18:60", "a:b", ""] {
            assert_eq!(next_at(now, of_day, bad), None, "{bad}");
        }
    }

    #[test]
    fn the_program_in_front_is_found_by_exe_or_title() {
        assert!(app_in_front(
            "VS Code",
            "Code.exe",
            "notes.md - Visual Studio Code"
        ));
        assert!(app_in_front(
            "Visual Studio Code",
            "Code.exe",
            "notes.md - Visual Studio Code"
        ));
        assert!(app_in_front(
            "Chrome",
            "chrome.exe",
            "Inbox - Google Chrome"
        ));
        assert!(app_in_front("Word", "WINWORD.EXE", "Document1 - Word"));
        assert!(app_in_front("notepad", "Notepad.exe", "Untitled - Notepad"));
        assert!(!app_in_front(
            "VS Code",
            "chrome.exe",
            "Inbox - Google Chrome"
        ));
        assert!(!app_in_front(
            "Word",
            "notepad.exe",
            "Wordle tips - Notepad"
        ));
        assert!(!app_in_front("", "Code.exe", "x - Visual Studio Code"));
    }

    #[test]
    fn a_daily_reminder_fires_and_comes_back_tomorrow() {
        let mut list = vec![Reminder {
            id: 1,
            text: "Run routine Morning".into(),
            at: Some(1000),
            app: None,
            routine: Some("Morning".into()),
            daily: true,
        }];
        let due = take_due(&mut list, 1000 + 2 * DAY + 5, "", "");
        assert_eq!(due.len(), 1, "a missed day fires once, not three times");
        assert_eq!(list[0].at, Some(1000 + 3 * DAY));
        assert!(take_due(&mut list, 1000 + 2 * DAY + 60, "", "").is_empty());
    }

    #[test]
    fn due_reminders_leave_the_list_once() {
        let r = |text: &str, at: Option<i64>, app: Option<&str>| Reminder {
            id: 0,
            text: text.into(),
            at,
            app: app.map(String::from),
            routine: None,
            daily: false,
        };
        let mut list = Vec::new();
        assert_eq!(add(&mut list, r("call Karim", Some(100), None)), 1);
        assert_eq!(add(&mut list, r("todo", None, Some("VS Code"))), 2);
        add(&mut list, r("later", Some(500), None));
        let due = take_due(&mut list, 100, "Code.exe", "a - Visual Studio Code");
        assert_eq!(due.iter().map(|d| d.id).collect::<Vec<_>>(), [1, 2]);
        assert_eq!(list.len(), 1);
        assert!(take_due(&mut list, 100, "Code.exe", "").is_empty());
        for i in 0..MAX {
            add(&mut list, r(&i.to_string(), Some(900), None));
        }
        assert_eq!(list.len(), MAX);
        assert_eq!(list[0].text, "0", "the oldest went");
        assert_eq!(
            describe(&r("call Karim", Some(1), None), Some("18:00")),
            "call Karim at 18:00"
        );
        assert_eq!(
            describe(&r("todo", None, Some("VS Code")), None),
            "todo when VS Code is open"
        );
    }
}
