//! Voice reminders (`teko_core::remind`): kept in `%APPDATA%\Teko\reminders.json`, checked every
//! few seconds; a due one chimes, shows a Windows notification and goes to the phone when the
//! Telegram link is on.

use crate::log;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::Mutex;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tauri::AppHandle;
use teko_core::remind::{self, Reminder};
use teko_core::sfx::Sfx;

const TICK: Duration = Duration::from_secs(3);
static RUNNING: AtomicBool = AtomicBool::new(false);
/// One writer at a time for the file (the voice command adds while the watcher takes).
static FILE: Mutex<()> = Mutex::new(());

fn path() -> std::path::PathBuf {
    teko_core::settings::default_path().with_file_name("reminders.json")
}

fn load() -> Vec<Reminder> {
    std::fs::read_to_string(path())
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

fn save(list: &[Reminder]) -> Result<(), String> {
    let p = path();
    let tmp = p.with_extension("json.tmp");
    let text = serde_json::to_string_pretty(list).map_err(|e| e.to_string())?;
    std::fs::write(&tmp, text)
        .and_then(|_| std::fs::rename(&tmp, &p))
        .map_err(|e| format!("Teko couldn't save the reminder: {e}"))
}

fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

/// The voice command's `remind` step. Returns what to tell the person.
pub fn add(
    app: &AppHandle,
    text: &str,
    at: Option<&str>,
    minutes: Option<u32>,
    program: Option<&str>,
) -> Result<String, String> {
    let when = match (program, at, minutes) {
        (Some(_), _, _) => None,
        (None, Some(t), _) => Some(
            remind::next_at(now(), teko_win::control::local_seconds_of_day(), t)
                .ok_or("That time is not one Teko understands.")?,
        ),
        (None, None, Some(m)) => Some(now() + i64::from(m) * 60),
        _ => return Err("Say when: a time, in some minutes, or when you open a program.".into()),
    };
    let r = Reminder {
        id: 0,
        text: text.to_string(),
        at: when,
        app: program.map(String::from),
        routine: None,
        daily: false,
    };
    {
        let _g = FILE.lock().unwrap_or_else(|e| e.into_inner());
        let mut list = load();
        remind::add(&mut list, r.clone());
        save(&list)?;
    }
    start(app);
    let said = match (program, at, minutes) {
        (None, None, Some(m)) => format!("{text} in {m} min"),
        _ => remind::describe(&r, at),
    };
    Ok(format!("I'll remind you: {said}"))
}

/// The watcher: started with the app, and again (once) when a reminder is added.
pub fn start(app: &AppHandle) {
    if RUNNING.swap(true, SeqCst) {
        return;
    }
    let app = app.clone();
    std::thread::spawn(move || loop {
        std::thread::sleep(TICK);
        let due = {
            let _g = FILE.lock().unwrap_or_else(|e| e.into_inner());
            let mut list = load();
            if list.is_empty() {
                continue;
            }
            let h = teko_win::foreground::get();
            let exe = teko_win::foreground::process_name(h).unwrap_or_default();
            let due = remind::take_due(&mut list, now(), &exe, &teko_win::foreground::title(h));
            if !due.is_empty() {
                if let Err(e) = save(&list) {
                    log(&format!("remind: {e}"));
                }
            }
            due
        };
        for r in due {
            fire(&app, &r);
        }
    });
}

/// A saved routine at `hhmm`, every day when `daily` (#124). Returns what to tell the person.
pub fn add_routine(app: &AppHandle, name: &str, hhmm: &str, daily: bool) -> Result<String, String> {
    let at = remind::next_at(now(), teko_win::control::local_seconds_of_day(), hhmm)
        .ok_or("That time is not one Teko understands.")?;
    {
        let _g = FILE.lock().unwrap_or_else(|e| e.into_inner());
        let mut list = load();
        remind::add(
            &mut list,
            Reminder {
                id: 0,
                text: format!("Run the routine {name}"),
                at: Some(at),
                app: None,
                routine: Some(name.to_string()),
                daily,
            },
        );
        save(&list)?;
    }
    start(app);
    Ok(format!(
        "I'll run {name} at {hhmm}{}.",
        if daily { " every day" } else { "" }
    ))
}

fn fire(app: &AppHandle, r: &Reminder) {
    if let Some(name) = &r.routine {
        log("remind: a scheduled routine is due");
        if let Err(e) = crate::routine::run(app, name) {
            log(&format!("remind: routine not run: {e}"));
        }
        return;
    }
    log("remind: a reminder is due");
    crate::sfx::play(app, Sfx::AllDone);
    crate::pebble::react(app, teko_core::life::TekoEvent::Answer);
    use tauri_plugin_notification::NotificationExt;
    let _ = app
        .notification()
        .builder()
        .title("Teko reminder")
        .body(&r.text)
        .show();
    let (app, words) = (app.clone(), format!("Reminder: {}", r.text));
    tauri::async_runtime::spawn(async move {
        let _ = crate::telegram::notify(&app, &words, &[]).await;
    });
}

/// Settings > Voice > Reminders: the reminders waiting, soonest first (app ones last).
#[tauri::command]
pub fn remind_list() -> Vec<Reminder> {
    let mut list = load();
    list.sort_by_key(|r| r.at.unwrap_or(i64::MAX));
    list
}

#[tauri::command]
pub fn remind_delete(id: u64) -> Result<Vec<Reminder>, String> {
    {
        let _g = FILE.lock().unwrap_or_else(|e| e.into_inner());
        let mut list = load();
        list.retain(|r| r.id != id);
        save(&list)?;
    }
    Ok(remind_list())
}
